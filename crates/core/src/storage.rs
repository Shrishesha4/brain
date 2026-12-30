//! What takes up space, how it grows, and safe ways to get it back.
//! Cleaning deletes only what a tool can download or build again. Apps and their files go to the Trash.
//! Docker volumes are measured but never removed, because databases live there.
mod scratch;

use crate::{Area, Context, Home, Result, bail, project::git};
use scratch::{InUse, weigh};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, mpsc::channel},
    thread,
    time::{Duration, SystemTime},
};

const MB: u64 = 1_000_000;
const DAY: u64 = 86_400;
/// Smaller things of the same kind are shown together.
const SMALL: u64 = 50 * MB;
/// Project build files are preselected once the project has been quiet this long.
const QUIET_DAYS: u64 = 30;

/// The Mac being measured. Tests use a temporary home folder and run none of the system's tools.
pub struct Mac<'a> {
    home: &'a Home,
    apps: Vec<PathBuf>,
    /// Temporary folders.
    temp: Vec<PathBuf>,
    /// Where macOS keeps compiled C and Swift headers.
    compiler: Option<PathBuf>,
    now: SystemTime,
    real: bool,
    /// Files that count as open in a test.
    open: Vec<PathBuf>,
}

impl<'a> Mac<'a> {
    pub fn new(home: &'a Home) -> Mac<'a> {
        let real = std::env::var_os("BRAIN_HOME").is_none();
        let mut mac = Mac { home, apps: vec![home.root.join("Applications")], temp: vec![home.root.join("tmp")], compiler: None, now: SystemTime::now(), real, open: Vec::new() };
        if real {
            let user = |name: &str| run("getconf", &[name], 5).and_then(|p| Path::new(p.trim()).canonicalize().ok());
            mac.apps.insert(0, "/Applications".into());
            mac.temp = [Some("/private/tmp".into()), user("DARWIN_USER_TEMP_DIR")].into_iter().flatten().collect();
            mac.compiler = user("DARWIN_USER_CACHE_DIR").map(|p| p.join("clang"));
        }
        mac
    }

    fn run(&self, program: &str, args: &[&str], seconds: u64) -> Option<String> {
        self.real.then(|| run(program, args, seconds)).flatten()
    }

    fn library(&self, p: &str) -> PathBuf {
        self.home.root.join("Library").join(p)
    }

    /// macOS hides sandboxed apps' data unless the app has Full Disk Access. Trying this file asks for nothing.
    pub fn full_access(&self) -> bool {
        fs::File::open(self.library("Application Support/com.apple.TCC/TCC.db")).is_ok()
    }

    /// Only if it is already running: starting Docker just to look would waste memory.
    fn docker(&self, args: &[&str]) -> Option<String> {
        self.run("docker", args, 60)
    }
    fn docker_up(&self) -> bool {
        match self.run("orbctl", &["status"], 5) {
            Some(s) => s.trim() == "Running",
            None => self.real && self.home.root.join(".docker/run/docker.sock").exists(),
        }
    }
}

/// Runs a tool with no input and gives up after a while, so a stuck one can't hang the window.
fn run(program: &str, args: &[&str], seconds: u64) -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut child = Command::new("/usr/bin/env")
        .arg(program)
        .args(args)
        // An app started from Finder gets a bare PATH.
        .env("PATH", format!("/opt/homebrew/bin:/usr/local/bin:{home}/.orbstack/bin:/usr/bin:/bin:/usr/sbin:/sbin"))
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut s = Vec::new();
        _ = out.read_to_end(&mut s);
        _ = tx.send(String::from_utf8_lossy(&s).into_owned());
    });
    let Ok(text) = rx.recv_timeout(Duration::from_secs(seconds)) else {
        _ = child.kill();
        _ = child.wait();
        return None;
    };
    child.wait().ok()?.success().then_some(text)
}

/// Space really taken on disk. Hard links count once, links are not followed, other disks are skipped.
pub fn size(path: &Path) -> u64 {
    let Ok(top) = fs::symlink_metadata(path) else { return 0 };
    let (mut seen, mut total, mut todo) = (HashSet::new(), 0, vec![path.to_path_buf()]);
    while let Some(p) = todo.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.dev() != top.dev() || (!m.is_dir() && m.nlink() > 1 && !seen.insert(m.ino())) {
            continue;
        }
        total += m.blocks() * 512;
        if m.is_dir() {
            todo.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        }
    }
    total
}

/// Runs `f` over everything, four at a time, keeping the order.
fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(0);
    let out = Mutex::new(Vec::with_capacity(items.len()));
    thread::scope(|s| {
        for _ in 0..4.min(items.len()) {
            s.spawn(|| {
                loop {
                    let i = {
                        let mut n = next.lock().unwrap();
                        *n += 1;
                        *n - 1
                    };
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    out.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::symlink_metadata(p).ok()?.modified().ok()
}

fn days_since(t: SystemTime) -> u64 {
    t.elapsed().unwrap_or_default().as_secs() / DAY
}

impl Mac<'_> {
    fn idle_days(&self, t: SystemTime) -> u64 {
        self.now.duration_since(t).unwrap_or_default().as_secs() / DAY
    }
}

fn day(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string()
}

// ---------------------------------------------------------------- things to clean

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Downloads,
    Builds,
    Docker,
    Temp,
    Agents,
    Apps,
}

#[derive(Clone, Debug)]
enum Act {
    Delete(Vec<PathBuf>),
    /// Entries of a temporary folder, which is outside the home folder.
    Temp(Vec<PathBuf>),
    Image(String),
    BuildCache,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub group: Group,
    pub name: String,
    pub detail: String,
    pub bytes: u64,
    /// Selected when the list opens.
    pub pick: bool,
    /// Why it can't be cleaned right now.
    pub blocked: Option<String>,
    #[serde(skip)]
    act: Act,
}

impl Item {
    /// Space that deleting this would give back.
    fn freed(&self) -> u64 {
        match &self.act {
            Act::Delete(p) | Act::Temp(p) => p.iter().map(|p| weigh(p).bytes).sum(),
            Act::Image(_) | Act::BuildCache => self.bytes,
        }
    }
}

#[derive(Serialize)]
pub struct Cleanable {
    pub items: Vec<Item>,
    /// Docker volumes, which are shown but never cleaned.
    pub volumes: u64,
    pub docker: bool,
}

/// (id, name, folders in the home folder, programs that may be using it, preselected, what happens)
type Cache = (&'static str, &'static str, &'static [&'static str], &'static [&'static str], bool, &'static str);
const AGAIN: &str = "Downloaded again when needed";
const CACHES: &[Cache] = &[
    ("homebrew", "Homebrew downloads", &["Library/Caches/Homebrew"], &["/Homebrew/brew"], true, "Old installers. Homebrew downloads them again if needed"),
    ("npm", "npm downloads", &[".npm/_cacache", ".npm/_npx"], &["npm", "npx"], true, AGAIN),
    ("pnpm", "pnpm downloads", &["Library/pnpm/store", "Library/Caches/pnpm"], &["pnpm"], true, "Downloaded again when needed. Installed projects keep working"),
    ("yarn", "Yarn downloads", &["Library/Caches/Yarn", ".yarn/berry/cache"], &["yarn"], true, AGAIN),
    ("bun", "Bun downloads", &[".bun/install/cache"], &["bun"], true, AGAIN),
    ("python", "Python downloads", &["Library/Caches/pip", "Library/Caches/uv", ".cache/uv", "Library/Caches/pypoetry"], &["pip", "pip3", "uv", "uvx", "poetry"], true, AGAIN),
    ("cargo", "Rust downloads", &[".cargo/registry/cache", ".cargo/registry/src", ".cargo/git"], &["cargo", "rustc"], true, AGAIN),
    ("go", "Go downloads and build files", &["go/pkg/mod", "Library/Caches/go-build"], &["go", "gopls"], true, "Downloaded and built again when needed"),
    ("mise", "mise downloads", &["Library/Caches/mise"], &["mise"], true, AGAIN),
    ("gradle", "Gradle downloads", &[".gradle/caches"], &["gradle", "GradleDaemon"], true, AGAIN),
    ("flutter", "Flutter packages", &[".pub-cache/hosted"], &["flutter", "dart"], true, AGAIN),
    ("cocoapods", "CocoaPods downloads", &["Library/Caches/CocoaPods"], &["pod"], true, AGAIN),
    ("node-gyp", "Node build headers", &["Library/Caches/node-gyp", "Library/Caches/electron", ".cache/electron"], &["node-gyp"], true, AGAIN),
    ("browsers", "Test browsers", &["Library/Caches/ms-playwright", ".cache/puppeteer", "Library/Caches/Cypress"], &["playwright", "cypress"], false, "Playwright, Puppeteer or Cypress must install them again"),
    ("models", "Hugging Face models", &[".cache/huggingface"], &[], false, "Large downloads. Keep them if you still use them"),
    ("xcode", "Xcode build files", &["Library/Developer/Xcode/DerivedData"], &["Xcode", "xcodebuild"], true, "Built again by Xcode"),
    ("devices", "Xcode device support", &["Library/Developer/Xcode/iOS DeviceSupport"], &["Xcode"], false, "Copied again when you connect that phone"),
    ("agent-codex", "Codex's own Python and Node", &[".cache/codex-runtimes"], &["codex", "Codex", "ChatGPT"], false, "A large download that Codex made for itself"),
    ("agent-grok", "Grok's plugin list", &[".grok/marketplace-cache"], &["grok", "agent-host"], false, AGAIN),
    ("agent-opencode", "OpenCode downloads", &[".cache/opencode"], &["opencode"], false, AGAIN),
    ("rust-builds", "Rust build files", &[".cargo/build"], &["cargo", "rustc"], false, "Every Rust project builds from scratch next time"),
];

const BUILDS: &[(&str, &str)] = &[
    ("node_modules", "installed packages"),
    ("target", "Rust build"),
    (".venv", "Python environment"),
    ("venv", "Python environment"),
    (".next", "Next.js build"),
    (".svelte-kit", "Svelte build"),
    (".turbo", "Turborepo cache"),
    ("dist", "build output"),
    ("build", "build output"),
    ("out", "build output"),
    ("coverage", "test coverage"),
    (".gradle", "Gradle files"),
    (".dart_tool", "Flutter files"),
    ("Pods", "CocoaPods packages"),
];

/// Matches a program by its name, or by a piece of its path when that contains a slash.
fn busy(processes: &str, programs: &[&str]) -> bool {
    processes.lines().any(|l| {
        programs.iter().any(|p| if p.contains('/') { l.contains(p) } else { l.split_whitespace().take(2).any(|w| w.rsplit('/').next() == Some(p)) })
    })
}

/// Folders where something other than a shell or an agent is running, such as a dev server.
fn working_dirs(mac: &Mac) -> Vec<PathBuf> {
    const QUIET: &[&str] = &["zsh", "bash", "sh", "fish", "login", "tmux", "brain", "claude", "codex", "grok", "agy", "opencode", "git", "lsof"];
    let uid = fs::metadata(&mac.home.root).map(|m| m.uid().to_string()).unwrap_or_default();
    let text = mac.run("lsof", &["-a", "-d", "cwd", "-Fcn", "-u", &uid], 15).unwrap_or_default();
    let mut skip = false;
    let mut out = Vec::new();
    for l in text.lines() {
        match l.split_at_checked(1) {
            Some(("c", name)) => skip = QUIET.contains(&name),
            Some(("n", path)) if !skip => out.push(PathBuf::from(path)),
            _ => {}
        }
    }
    out
}

/// Rebuildable folders inside projects. Only those git ignores and tracks nothing in:
/// some projects keep real source in a folder called "build".
fn builds(home: &Home) -> Vec<(PathBuf, String, PathBuf, &'static str)> {
    let mut found = Vec::new();
    for area in Area::PROJECTS {
        let Some(base) = home.dir(area) else { continue };
        for name in crate::project::folders(home, area) {
            let project = base.join(&name);
            let mut todo = vec![project.clone()];
            // Folders that may be build files are checked together, because starting git for each one is slow.
            while !todo.is_empty() {
                let mut maybe: Vec<(PathBuf, &str)> = Vec::new();
                while let Some(dir) = todo.pop() {
                    for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
                        let file = e.file_name();
                        let file = file.to_string_lossy();
                        if !e.file_type().is_ok_and(|t| t.is_dir()) || file == ".git" {
                            continue;
                        }
                        match BUILDS.iter().find(|(n, _)| *n == file) {
                            Some((_, what)) => maybe.push((e.path(), what)),
                            None => todo.push(e.path()),
                        }
                    }
                }
                let sure = rebuildable(&project, &maybe.iter().map(|m| m.0.clone()).collect::<Vec<_>>());
                for (path, what) in maybe {
                    if sure.contains(&path) {
                        found.push((project.clone(), name.clone(), path, what));
                    } else if !path.ends_with("node_modules") {
                        // Not ours to judge, but a tracked "build" folder can hold a node_modules.
                        todo.push(path);
                    }
                }
            }
        }
    }
    found
}

/// Which of these folders git ignores and tracks nothing in.
fn rebuildable(project: &Path, dirs: &[PathBuf]) -> HashSet<PathBuf> {
    let mut repos: BTreeMap<PathBuf, Vec<&PathBuf>> = BTreeMap::new();
    for d in dirs {
        // A project can hold other repositories, and each answers only for itself.
        let repo = d.ancestors().skip(1).take_while(|a| a.starts_with(project)).find(|a| fs::symlink_metadata(a.join(".git")).is_ok());
        if let Some(repo) = repo {
            repos.entry(repo.into()).or_default().push(d);
        }
    }
    let mut sure = HashSet::new();
    for (repo, dirs) in repos {
        for some in dirs.chunks(200) {
            let paths: Vec<String> = some.iter().map(|d| d.to_string_lossy().into_owned()).collect();
            let ask = |first: &[&str]| git(&repo, &first.iter().copied().chain(paths.iter().map(String::as_str)).collect::<Vec<_>>());
            // git reports an error when none is ignored, and then there is nothing to offer.
            let (Some(ignored), Some(tracked)) = (ask(&["-c", "core.quotePath=false", "check-ignore", "--"]), ask(&["ls-files", "-z", "--"])) else { continue };
            let ignored: HashSet<&str> = ignored.lines().collect();
            let holds: HashSet<PathBuf> = tracked.split('\0').filter(|t| !t.is_empty()).flat_map(|t| repo.join(t).ancestors().map(Path::to_path_buf).collect::<Vec<_>>()).collect();
            sure.extend(some.iter().zip(&paths).filter(|(d, p)| ignored.contains(p.as_str()) && !holds.contains(**d)).map(|(d, _)| (*d).clone()));
        }
    }
    sure
}

/// Days since the project was last touched, going by git and by the folder itself.
fn quiet_days(project: &Path, dir: &Path) -> u64 {
    [project.join(".git/index"), project.join(".git/HEAD"), project.join(".git/logs/HEAD"), dir.to_path_buf()].iter().filter_map(|p| modified(p)).map(days_since).min().unwrap_or(0)
}

/// Docker prints sizes like "1.3GB".
fn parse_size(s: &str) -> u64 {
    let s = s.trim();
    let n = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let unit = match s[n..].to_ascii_lowercase().as_str() {
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => 1.0,
    };
    (s[..n].parse::<f64>().unwrap_or(0.0) * unit).round() as u64
}

/// Images, build cache that can go, containers, volumes.
fn docker_sizes(mac: &Mac) -> [u64; 4] {
    let text = mac.docker(&["system", "df", "--format", "{{.Type}}\t{{.Size}}\t{{.Reclaimable}}"]).unwrap_or_default();
    let get = |kind: &str, col: usize| text.lines().find(|l| l.starts_with(kind)).and_then(|l| l.split('\t').nth(col)).map_or(0, |s| parse_size(s.split(' ').next().unwrap_or("")));
    [get("Images", 1), get("Build Cache", 2), get("Containers", 1), get("Local Volumes", 1)]
}

fn docker_items(mac: &Mac, build_cache: u64) -> Vec<Item> {
    let ours = mac.docker(&["images", "-q", "--no-trunc", "--filter", "label=dev.sbx.image=1"]).unwrap_or_default();
    let ids = mac.docker(&["ps", "-aq", "--no-trunc"]).unwrap_or_default();
    let mut ask = vec!["inspect", "-f", "{{.Image}}"];
    ask.extend(ids.split_whitespace());
    let used = if ask.len() > 3 { mac.docker(&ask) } else { Some(String::new()) };
    // Without knowing what is in use, offer nothing.
    let Some(used) = used else { return Vec::new() };
    let list = mac.docker(&["images", "--no-trunc", "--format", "{{.ID}}\t{{.Repository}}:{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}"]).unwrap_or_default();
    let mut out: Vec<Item> = list
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (id, name, bytes, age) = (f.next()?, f.next()?, parse_size(f.next()?), f.next()?);
            let sandbox = ours.contains(id);
            let target = if name.contains("<none>") { id } else { name };
            (!used.contains(id)).then(|| Item {
                id: format!("image:{target}"),
                group: Group::Docker,
                name: if name.contains("<none>") { "Unnamed image".into() } else { name.into() },
                detail: if sandbox { "Used by sbx. Made again the next time you need it".into() } else { format!("Image no container uses, made {age}") },
                bytes,
                pick: false,
                blocked: None,
                act: Act::Image(target.into()),
            })
        })
        .collect();
    out.push(Item {
        id: "docker-build-cache".into(),
        group: Group::Docker,
        name: "Docker build cache".into(),
        detail: "The next image build takes longer".into(),
        bytes: build_cache,
        pick: true,
        blocked: None,
        act: Act::BuildCache,
    });
    out
}

pub fn cleanable(mac: &Mac) -> Cleanable {
    // Docker takes a few seconds to answer, so it is asked while the folders are measured.
    let (mut items, docker) = thread::scope(|s| {
        let docker = s.spawn(|| {
            mac.docker_up().then(|| {
                let [_, cache, _, volumes] = docker_sizes(mac);
                (docker_items(mac, cache), volumes)
            })
        });
        (on_disk(mac), docker.join().unwrap_or_default())
    });
    let running = docker.is_some();
    let (more, volumes) = docker.unwrap_or_default();
    items.extend(more);
    items.retain(|i| i.bytes >= 5 * MB);
    items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    Cleanable { items, volumes, docker: running }
}

fn on_disk(mac: &Mac) -> Vec<Item> {
    let home = mac.home;
    let processes = mac.run("ps", &["-Axo", "command="], 5).unwrap_or_default();
    let mut items: Vec<Item> = CACHES
        .iter()
        .map(|(id, name, dirs, programs, pick, detail)| {
            let blocked = busy(&processes, programs).then(|| "In use right now".to_string());
            Item {
                id: format!("cache:{id}"),
                group: if id.ends_with("builds") || *id == "xcode" {
                    Group::Builds
                } else if id.starts_with("agent") {
                    Group::Agents
                } else {
                    Group::Downloads
                },
                name: (*name).into(),
                detail: (*detail).into(),
                bytes: 0,
                pick: *pick && blocked.is_none(),
                blocked,
                act: Act::Delete(dirs.iter().map(|d| home.root.join(d)).collect()),
            }
        })
        .collect();

    let dirs = working_dirs(mac);
    for (project, name, path, what) in builds(home) {
        let quiet = quiet_days(&project, &path);
        let blocked = dirs.iter().any(|d| d.starts_with(&project)).then(|| format!("Something is running in {name}"));
        items.push(Item {
            id: format!("build:{}", path.display()),
            group: Group::Builds,
            name: format!("{name}: {what}"),
            detail: format!("{} · {}", path.strip_prefix(&project).unwrap_or(&path).display(), if quiet == 0 { "used today".into() } else { format!("quiet for {}", scratch::days(quiet)) }),
            bytes: 0,
            pick: blocked.is_none() && quiet >= QUIET_DAYS,
            blocked,
            act: Act::Delete(vec![path]),
        });
    }

    let known: Vec<&str> = CACHES.iter().flat_map(|c| c.2).filter_map(|d| d.strip_prefix("Library/Caches/")).collect();
    let installed = installed(mac);
    let mut caches = Vec::new();
    for name in names(&mac.library("Caches")) {
        if name.starts_with("com.apple.") || known.contains(&name.as_str()) {
            continue;
        }
        let Some(app) = owner(&installed, "Caches", &name) else { continue };
        caches.push((app, name));
    }
    for (id, dirs) in ALIASES {
        let Some(app) = installed.iter().find(|a| a.id == *id) else { continue };
        caches.extend(dirs.iter().filter_map(|d| d.strip_prefix("Library/Caches/")).map(|d| (app, d.to_string())));
    }
    for (app, name) in caches {
        let running = processes.contains(&format!("{}/", app.path.display()));
        items.push(Item {
            id: format!("appcache:{name}"),
            group: Group::Apps,
            name: format!("{} cache", app.name),
            detail: "The app fills it again".into(),
            bytes: 0,
            pick: !running,
            blocked: running.then(|| format!("Quit {} first", app.name)),
            act: Act::Delete(vec![mac.library("Caches").join(&name)]),
        });
    }

    if let Some(dir) = &mac.compiler {
        let blocked = busy(&processes, &["clang", "swiftc", "swift-frontend", "xcodebuild"]).then(|| "In use right now".to_string());
        let detail = "Prepared C and Swift headers. Made again by the next build".into();
        items.push(Item { id: "cache:compiler".into(), group: Group::Builds, name: "Compiler cache".into(), detail, bytes: 0, pick: blocked.is_none(), blocked, act: Act::Temp(vec![dir.clone()]) });
    }
    let used = InUse::now(mac, &processes);
    items.extend(scratch::unowned_caches(mac, &installed, &used));
    items.extend(scratch::agents(mac, &used));

    let sizes = each(&items, |i| i.freed());
    items.iter_mut().zip(sizes).for_each(|(i, s)| i.bytes = s);
    items.extend(scratch::temporary(mac, &used));
    merge_small_builds(items)
}

/// A project with many worktrees has dozens of small build folders. They are shown as one.
fn merge_small_builds(items: Vec<Item>) -> Vec<Item> {
    let (small, mut out): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| i.id.starts_with("build:") && i.bytes < SMALL);
    let mut groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for i in small {
        groups.entry(i.name.split(": ").next().unwrap_or_default().into()).or_default().push(i);
    }
    for (project, mut list) in groups {
        if list.len() == 1 {
            out.append(&mut list);
            continue;
        }
        let paths = list.iter().flat_map(|i| if let Act::Delete(p) = &i.act { p.clone() } else { Vec::new() }).collect();
        out.push(Item {
            id: format!("builds:{project}"),
            group: Group::Builds,
            name: format!("{project}: {} smaller build folders", list.len()),
            detail: "Build output and installed packages".into(),
            bytes: list.iter().map(|i| i.bytes).sum(),
            pick: list.iter().all(|i| i.pick),
            blocked: list.iter().find_map(|i| i.blocked.clone()),
            act: Act::Delete(paths),
        });
    }
    out
}

#[derive(Default, Serialize)]
pub struct Done {
    pub freed: u64,
    pub failed: Vec<String>,
}

/// Takes ids, not paths, and looks everything up again first, so only what the list offers now can go.
pub fn clean(mac: &Mac, ids: &[String]) -> Done {
    let mut done = Done::default();
    let items = cleanable(mac).items;
    for id in ids {
        let Some(i) = items.iter().find(|i| i.id == *id) else {
            done.failed.push(format!("{}: no longer on the list, so it was left alone", id.split_once(':').map_or(id.as_str(), |x| x.1)));
            continue;
        };
        let result = match (&i.blocked, &i.act) {
            (Some(why), _) => Err(anyhow::anyhow!("{why}")),
            (_, Act::Delete(paths)) => paths.iter().try_for_each(|p| delete(mac.home, p)),
            (_, Act::Temp(paths)) => paths.iter().try_for_each(|p| scratch::delete_temp(mac, p)),
            // Never forced, so Docker also refuses if a container needs the image.
            (_, Act::Image(name)) => mac.docker(&["image", "rm", name]).map(|_| ()).context("Docker refused"),
            (_, Act::BuildCache) => mac.docker(&["builder", "prune", "-af"]).map(|_| ()).context("Docker refused"),
        };
        let left = if result.is_ok() { 0 } else { i.freed() };
        done.freed += i.bytes.saturating_sub(left);
        if let Err(e) = result {
            done.failed.push(format!("{}: {e}", i.name));
        }
    }
    done
}

fn delete(home: &Home, path: &Path) -> Result<()> {
    let Ok(m) = fs::symlink_metadata(path) else { return Ok(()) };
    let inside = path.strip_prefix(&home.root).is_ok_and(|r| r.components().count() >= 2);
    // The folder's real place must match, so a link higher up can't lead somewhere else.
    if !(m.is_dir() || m.is_file()) || !inside || path.canonicalize()? != path {
        bail!("not a plain file or folder, left alone");
    }
    remove_all(path, m.is_dir())
}

fn remove_all(path: &Path, folder: bool) -> Result<()> {
    if !folder {
        return Ok(fs::remove_file(path)?);
    }
    if fs::remove_dir_all(path).is_err() {
        // Go marks its downloads read-only.
        let mut todo = vec![path.to_path_buf()];
        while let Some(d) = todo.pop() {
            _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
            todo.extend(fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
        }
        fs::remove_dir_all(path)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- apps

#[derive(Clone, Debug)]
struct Installed {
    id: String,
    name: String,
    path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub data: Vec<Part>,
    pub data_bytes: u64,
    pub used: Option<String>,
    pub running: bool,
    /// Set when the app or its data is kept on purpose.
    pub note: Option<String>,
    pub removable: bool,
}

/// Something left behind by an app that is gone.
#[derive(Clone, Debug, Serialize)]
pub struct Leftover {
    pub id: String,
    pub detail: String,
    pub parts: Vec<Part>,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct Apps {
    pub apps: Vec<App>,
    pub leftovers: Vec<Leftover>,
    pub full_access: bool,
}

const PLACES: &[&str] = &["Application Support", "Caches", "HTTPStorages", "WebKit", "Saved Application State", "Logs", "Preferences", "LaunchAgents", "Application Scripts", "Containers", "Group Containers"];
/// Folders that don't carry the app's own name or id.
const ALIASES: &[(&str, &[&str])] = &[
    ("com.brave.Browser", &["Library/Application Support/BraveSoftware/Brave-Browser", "Library/Caches/BraveSoftware/Brave-Browser"]),
    ("com.google.Chrome", &["Library/Application Support/Google/Chrome", "Library/Caches/Google/Chrome"]),
    ("com.microsoft.VSCode", &["Library/Application Support/Code", ".vscode"]),
    ("com.t3tools.t3code", &["Library/Application Support/t3code-v2", "Library/Application Support/t3code-backend-recovery", ".t3"]),
    ("com.openai.codex", &["Library/Application Support/Codex", "Library/Application Support/OpenAI", "Library/Caches/Codex"]),
    ("com.cmuxterm.app", &[".cmuxterm"]),
];
/// Their data holds Docker volumes, so it is never offered for removal.
const DATABASES: &[&str] = &["dev.kdrag0n.MacVirt", "com.docker.docker"];
const SELF: &str = "fyi.shesha.brain";

fn installed(mac: &Mac) -> Vec<Installed> {
    let mut paths = Vec::new();
    for dir in &mac.apps {
        for n in names(dir) {
            let p = dir.join(&n);
            if n.ends_with(".app") {
                paths.push(p);
            } else if p.is_dir() {
                paths.extend(names(&p).into_iter().filter(|n| n.ends_with(".app")).map(|n| p.join(n)));
            }
        }
    }
    let found = each(&paths, |p| {
        let plist = p.join("Contents/Info.plist");
        let id = run("plutil", &["-extract", "CFBundleIdentifier", "raw", &plist.to_string_lossy()], 5)?;
        Some(Installed { id: id.trim().into(), name: p.file_stem()?.to_string_lossy().into_owned(), path: p.clone() })
    });
    found.into_iter().flatten().filter(|a| !a.id.is_empty() && !a.id.starts_with("com.apple.Safari")).collect()
}

/// The app id a file in the Library is named after, without the decoration macOS adds.
fn plain<'n>(place: &str, name: &'n str) -> &'n str {
    let mut n = name;
    for end in [".plist", ".savedState", ".binarycookies"] {
        n = n.strip_suffix(end).unwrap_or(n);
    }
    if matches!(place, "Group Containers" | "Application Scripts") {
        n = n.strip_prefix("group.").unwrap_or(n);
        if let Some((team, rest)) = n.split_once('.')
            && team.len() == 10
            && team.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            n = rest;
        }
    }
    n
}

fn under(id: &str, app: &str) -> bool {
    id.len() >= app.len() && id.is_char_boundary(app.len()) && id[..app.len()].eq_ignore_ascii_case(app) && matches!(id.as_bytes().get(app.len()), None | Some(b'.' | b'-'))
}

/// The installed app a Library entry belongs to. The longest id wins, so a beta keeps its own data.
fn owner<'a>(installed: &'a [Installed], place: &str, name: &str) -> Option<&'a Installed> {
    let id = plain(place, name);
    let named = matches!(place, "Application Support" | "Caches" | "Logs");
    installed.iter().filter(|a| under(id, &a.id)).max_by_key(|a| a.id.len()).or_else(|| installed.iter().find(|a| named && a.name.eq_ignore_ascii_case(name)))
}

fn places(mac: &Mac, full: bool) -> impl Iterator<Item = (&'static str, String)> {
    // Looking into other apps' containers makes macOS ask the user, unless access was already given.
    let list: Vec<_> = PLACES.iter().filter(|p| full || !matches!(**p, "Containers" | "Group Containers" | "Application Scripts")).flat_map(|p| names(&mac.library(p)).into_iter().map(move |n| (*p, n))).collect();
    list.into_iter().filter(|(_, n)| !n.starts_with("com.apple.") && !n.starts_with('.'))
}

pub fn apps(mac: &Mac) -> Apps {
    let full = mac.full_access();
    let installed = installed(mac);
    let entries: Vec<_> = places(mac, full).collect();
    let processes = mac.run("ps", &["-Axo", "comm="], 5).unwrap_or_default();
    let mut apps = each(&installed, |a| {
        let mut data: Vec<PathBuf> = entries.iter().filter(|(p, n)| owner(&installed, p, n).is_some_and(|o| o.path == a.path)).map(|(p, n)| mac.library(p).join(n)).collect();
        data.extend(ALIASES.iter().filter(|(id, _)| *id == a.id).flat_map(|(_, d)| *d).map(|d| mac.home.root.join(d)).filter(|p| p.exists()));
        let used = mac
            .run("mdls", &["-raw", "-name", "kMDItemLastUsedDate", &a.path.to_string_lossy()], 5)
            // Spotlight answers in UTC.
            .and_then(|s| chrono::DateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M:%S %z").ok())
            .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
            // Works without Spotlight: apps save their settings while they are used.
            .or_else(|| [mac.library(&format!("Preferences/{}.plist", a.id)), mac.library(&format!("Saved Application State/{}.savedState", a.id))].iter().filter_map(|p| modified(p)).max().map(day));
        let (databases, me) = (DATABASES.contains(&a.id.as_str()), a.id == SELF);
        let mut data: Vec<Part> = data.into_iter().map(|p| Part { bytes: size(&p), path: p }).collect();
        data.sort_by_key(|p| std::cmp::Reverse(p.bytes));
        App {
            bytes: size(&a.path),
            data_bytes: data.iter().map(|p| p.bytes).sum(),
            data: if databases || me { Vec::new() } else { data },
            used,
            running: processes.contains(&format!("{}/", a.path.display())),
            note: if me {
                Some("This app. Its data is your notes index.".into())
            } else if databases {
                Some("Its data holds your Docker databases, so only the app itself can be removed here.".into())
            } else {
                None
            },
            removable: !me,
            id: a.id.clone(),
            name: a.name.clone(),
            path: a.path.clone(),
        }
    });
    apps.sort_by_key(|a| std::cmp::Reverse(a.bytes + a.data_bytes));
    let leftovers = leftovers(mac, &installed, &entries);
    Apps { apps, leftovers, full_access: full }
}

/// Command-line tools, which keep files in the Library too.
fn programs(mac: &Mac) -> HashSet<String> {
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"].iter().filter(|_| mac.real).map(PathBuf::from);
    let own = [".local/bin", ".cargo/bin", ".local/share/mise/shims"].iter().map(|d| mac.home.root.join(d));
    shared.chain(own).flat_map(|d| names(&d)).map(|n| n.to_ascii_lowercase()).collect()
}

fn leftovers(mac: &Mac, installed: &[Installed], entries: &[(&'static str, String)]) -> Vec<Leftover> {
    const STARTS: &[&str] = &["com", "org", "net", "io", "dev", "app", "me", "co", "ai", "in", "de", "fr", "uk", "sh", "tv", "so", "xyz"];
    let vendor = |id: &str| id.splitn(3, '.').take(2).collect::<Vec<_>>().join(".").to_ascii_lowercase();
    let vendors: HashSet<String> = installed.iter().map(|a| vendor(&a.id)).collect();
    let programs = programs(mac);
    let mut found: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for (place, name) in entries {
        let id = plain(place, name);
        let parts: Vec<&str> = id.split('.').collect();
        let app_like = parts.len() >= 3 && STARTS.contains(&parts[0]) && parts.iter().all(|p| !p.is_empty());
        let program = parts.last().is_some_and(|l| programs.contains(&l.to_ascii_lowercase()));
        if app_like && !program && owner(installed, place, name).is_none() && !vendors.contains(&vendor(id)) {
            found.entry(parts[..3].join(".")).or_default().push(mac.library(place).join(name));
        }
    }
    // Ask macOS too: the app may simply live somewhere else.
    let ids: Vec<&str> = found.keys().map(String::as_str).collect();
    if mac.real && !ids.is_empty() {
        const SCRIPT: &str = "ObjC.import('AppKit'); function run(a){return a.filter(function(i){return $.NSWorkspace.sharedWorkspace.URLForApplicationWithBundleIdentifier(i).isNil()}).join('\\n')}";
        let mut ask = vec!["-l", "JavaScript", "-e", SCRIPT];
        ask.extend(&ids);
        let gone: HashSet<String> = mac.run("osascript", &ask, 15).unwrap_or_default().lines().map(str::to_string).collect();
        found.retain(|id, _| gone.contains(id));
    }
    let list: Vec<(String, Vec<PathBuf>)> = found.into_iter().collect();
    let mut out: Vec<Leftover> = each(&list, |(id, paths)| {
        let parts: Vec<Part> = paths.iter().map(|p| Part { path: p.clone(), bytes: size(p) }).collect();
        Leftover { id: id.clone(), detail: "No installed app uses this name".into(), bytes: parts.iter().map(|p| p.bytes).sum(), parts }
    });
    out.retain(|l| l.bytes >= 100_000);
    out.extend(scratch::folders(mac, installed, &programs));
    out.sort_by_key(|l| std::cmp::Reverse(l.bytes));
    out.extend(scratch::startup(mac));
    for (token, _) in casks(mac).into_iter().filter(|(_, apps)| !apps.is_empty() && !apps.iter().any(|a| mac.apps.iter().any(|d| d.join(a).exists()))) {
        out.push(Leftover { id: format!("cask:{token}"), detail: "The app is gone, but Homebrew still lists it and could install it again on an upgrade".into(), parts: Vec::new(), bytes: size(&Path::new("/opt/homebrew/Caskroom").join(token)) });
    }
    out
}

/// Homebrew's installed apps: its name for each, and the app files it put in place.
fn casks(mac: &Mac) -> Vec<(String, Vec<String>)> {
    let text = mac.run("brew", &["info", "--cask", "--json=v2", "--installed"], 30).unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let list = v["casks"].as_array().cloned().unwrap_or_default();
    list.iter()
        .filter_map(|c| {
            let apps = c["artifacts"].as_array()?.iter().filter_map(|a| a["app"].as_array()).flatten().filter_map(|a| a.as_str().map(str::to_string)).collect();
            Some((c["token"].as_str()?.to_string(), apps))
        })
        .collect()
}

fn trash(mac: &Mac, path: &Path) -> Result<()> {
    if !path.starts_with(&mac.home.root) && !mac.apps.iter().any(|d| path.starts_with(d)) {
        bail!("outside your own folders, left alone");
    }
    if fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    if !mac.real {
        let bin = mac.home.root.join(".Trash");
        fs::create_dir_all(&bin)?;
        return Ok(fs::rename(path, bin.join(path.file_name().context("no name")?))?);
    }
    let text = path.to_string_lossy();
    _ = run("/usr/bin/trash", &[&text], 60);
    if fs::symlink_metadata(path).is_ok() {
        // Finder may move apps that other programs may not, and asks for a password when one is needed.
        _ = run("osascript", &["-e", "on run a", "-e", "tell application \"Finder\" to delete (POSIX file (item 1 of a) as alias)", "-e", "end run", &text], 120);
    }
    if fs::symlink_metadata(path).is_ok() {
        bail!("macOS didn't allow it. Drag it to the Trash in Finder instead");
    }
    Ok(())
}

pub fn uninstall(mac: &Mac, id: &str, with_data: bool) -> Result<Done> {
    let all = apps(mac).apps;
    let app = all.iter().find(|a| a.id == id).context("that app is already gone")?;
    if !app.removable {
        bail!("Brain can't remove itself");
    }
    if app.running {
        bail!("Quit {} first", app.name);
    }
    let file = app.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let cask = casks(mac).into_iter().find(|(_, apps)| apps.contains(&file));
    trash(mac, &app.path).with_context(|| app.name.clone())?;
    let mut done = Done { freed: app.bytes, failed: Vec::new() };
    if with_data {
        for p in &app.data {
            match trash(mac, &p.path) {
                Ok(()) => done.freed += p.bytes,
                Err(e) => done.failed.push(format!("{}: {e}", p.path.display())),
            }
        }
    }
    if let Some((token, _)) = cask
        && forget(mac, &token).is_err()
    {
        done.failed.push(format!("Homebrew still lists it. Run: brew uninstall --cask --force {token}"));
    }
    Ok(done)
}

/// Otherwise Homebrew would install the app again on its next upgrade.
fn forget(mac: &Mac, token: &str) -> Result<()> {
    mac.run("brew", &["uninstall", "--cask", "--force", token], 90).map(|_| ()).context("Homebrew refused")
}

pub fn remove_leftovers(mac: &Mac, ids: &[String]) -> Done {
    let mut done = Done::default();
    let all = apps(mac).leftovers;
    for l in all.iter().filter(|l| ids.contains(&l.id)) {
        let result = match l.id.strip_prefix("cask:") {
            Some(token) => forget(mac, token),
            None => l.parts.iter().try_for_each(|p| trash(mac, &p.path)),
        };
        match result {
            Ok(()) => done.freed += l.bytes,
            Err(e) => done.failed.push(format!("{}: {e}", l.id)),
        }
    }
    done
}

// ---------------------------------------------------------------- growth

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    /// Seconds since 1970.
    pub at: i64,
    pub total: u64,
    pub free: u64,
    /// "apps", "projects", "caches", "docker", "tools" and "temp".
    pub kinds: BTreeMap<String, u64>,
    pub places: BTreeMap<String, u64>,
}

#[derive(Serialize)]
pub struct Grown {
    pub since: i64,
    /// Change in used space.
    pub used: i64,
    pub kinds: BTreeMap<String, i64>,
    /// The places that grew most.
    pub places: Vec<(String, i64)>,
}

#[derive(Serialize)]
pub struct Overview {
    pub now: Option<Snapshot>,
    pub grown: Option<Grown>,
}

const TEMP: &str = "Temporary files";

fn history(home: &Home) -> Vec<Snapshot> {
    let text = fs::read_to_string(home.data.join("storage.jsonl")).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Reads what was last measured. Quick, unlike `record`.
pub fn overview(home: &Home) -> Overview {
    let mut all = history(home);
    let Some(now) = all.pop() else { return Overview { now: None, grown: None } };
    // Compare with a week ago, or with the start if that is more recent.
    let week = now.at - 7 * DAY as i64;
    let old = all.iter().rev().find(|s| s.at <= week).or_else(|| all.first().filter(|s| now.at - s.at > 12 * 3600));
    let grown = old.map(|old| {
        // Something Brain only started measuring since then hasn't grown.
        let new: Vec<&str> = if old.kinds.contains_key("temp") { Vec::new() } else { vec!["temp", TEMP] };
        let diff = |a: &BTreeMap<String, u64>, b: &BTreeMap<String, u64>| -> BTreeMap<String, i64> {
            a.keys().chain(b.keys()).filter(|k| !new.contains(&k.as_str())).map(|k| (k.clone(), a.get(k).copied().unwrap_or(0) as i64 - b.get(k).copied().unwrap_or(0) as i64)).collect()
        };
        let mut places: Vec<_> = diff(&now.places, &old.places).into_iter().filter(|(_, d)| *d >= 50 * MB as i64).collect();
        places.sort_by_key(|(_, d)| std::cmp::Reverse(*d));
        places.truncate(6);
        Grown { since: old.at, used: old.free as i64 - now.free as i64, kinds: diff(&now.kinds, &old.kinds), places }
    });
    Overview { now: Some(now), grown }
}

pub fn last_recorded(home: &Home) -> i64 {
    history(home).last().map_or(0, |s| s.at)
}

/// Measures everything and remembers it. One measurement is kept per day.
pub fn record(mac: &Mac) -> Result<Overview> {
    let home = mac.home;
    let mut spots: Vec<(&str, String, Vec<PathBuf>)> = Vec::new();
    let installed = installed(mac);
    // Without containers, so that days with and without full access can be compared.
    let entries: Vec<_> = places(mac, false).collect();
    for a in &installed {
        let mut paths = vec![a.path.clone()];
        // Tool downloads in Caches are counted as caches below.
        paths.extend(entries.iter().filter(|(p, n)| owner(&installed, p, n).is_some_and(|o| o.path == a.path)).map(|(p, n)| mac.library(p).join(n)));
        paths.extend(ALIASES.iter().filter(|(id, _)| *id == a.id).flat_map(|(_, d)| *d).map(|d| home.root.join(d)));
        spots.push(("apps", a.name.clone(), paths));
    }
    for area in Area::PROJECTS {
        for name in crate::project::folders(home, area) {
            spots.extend(home.dir(area).map(|d| ("projects", format!("{area}/{name}"), vec![d.join(&name)])));
        }
    }
    spots.extend(CACHES.iter().map(|c| ("caches", c.1.to_string(), c.2.iter().map(|d| home.root.join(d)).collect())));
    const TOOLS: &[(&str, &[&str])] = &[
        ("Claude Code", &[".claude", ".local/share/claude"]),
        ("Codex", &[".codex"]),
        ("Grok", &[".grok"]),
        ("Antigravity", &[".gemini"]),
        ("OpenCode", &[".opencode", ".local/share/opencode"]),
        ("Cursor", &[".cursor"]),
        ("Rust toolchains", &[".rustup"]),
        ("mise tools", &[".local/share/mise"]),
        ("Ollama models", &[".ollama"]),
    ];
    spots.extend(TOOLS.iter().map(|(n, d)| ("tools", n.to_string(), d.iter().map(|d| home.root.join(d)).collect())));
    if mac.real {
        spots.push(("tools", "Homebrew tools".into(), vec!["/opt/homebrew/Cellar".into()]));
    }

    spots.push(("temp", TEMP.into(), mac.temp.iter().chain(&mac.compiler).cloned().collect()));

    // Temporary folders are full of copies that share their space, so only there is the difference worth measuring.
    let sizes = each(&spots, |(kind, _, paths)| paths.iter().map(|p| if *kind == "temp" { weigh(p).bytes } else { size(p) }).sum::<u64>());
    let mut now = Snapshot { at: chrono::Utc::now().timestamp(), ..Default::default() };
    let mut add = |kind: &str, name: String, bytes: u64| {
        *now.kinds.entry(kind.into()).or_default() += bytes;
        if bytes >= MB {
            now.places.insert(name, bytes);
        }
    };
    spots.into_iter().zip(sizes).for_each(|((kind, name, _), bytes)| add(kind, name, bytes));
    let before = history(home);
    if mac.docker_up() {
        let [images, cache, containers, volumes] = docker_sizes(mac);
        add("docker", "Docker images and cache".into(), images + cache + containers);
        add("docker", "Docker volumes".into(), volumes);
    } else if let Some(last) = before.last() {
        // Docker is off, so carry over what it last held instead of showing a false drop.
        for n in ["Docker images and cache", "Docker volumes"] {
            add("docker", n.into(), last.places.get(n).copied().unwrap_or(0));
        }
    }
    (now.total, now.free) = disk(mac);

    let same_day = |a: i64, b: i64| day(SystemTime::UNIX_EPOCH + Duration::from_secs(a.max(0) as u64)) == day(SystemTime::UNIX_EPOCH + Duration::from_secs(b.max(0) as u64));
    let mut all: Vec<Snapshot> = before.into_iter().filter(|s| !same_day(s.at, now.at) && now.at - s.at < 400 * DAY as i64).collect();
    all.push(now);
    fs::create_dir_all(&home.data)?;
    let tmp = home.data.join(format!("storage.{}.tmp", std::process::id()));
    let mut f = fs::File::create(&tmp)?;
    for s in &all {
        writeln!(f, "{}", serde_json::to_string(s)?)?;
    }
    fs::rename(tmp, home.data.join("storage.jsonl"))?;
    Ok(overview(home))
}

fn disk(mac: &Mac) -> (u64, u64) {
    let text = run("df", &["-k", &mac.home.root.to_string_lossy()], 5).unwrap_or_default();
    let mut f = text.lines().nth(1).unwrap_or("").split_whitespace().skip(1).filter_map(|n| n.parse::<u64>().ok());
    let (total, _, free) = (f.next().unwrap_or(0), f.next(), f.next().unwrap_or(0));
    (total * 1024, free * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(Home);
    impl Temp {
        fn new(name: &str) -> Temp {
            let root = std::env::temp_dir().join(format!("brain-storage-{name}-{}", std::process::id()));
            _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Temp(Home::at(&root))
        }
        fn mac(&self) -> Mac<'_> {
            Mac { home: &self.0, apps: vec![self.0.root.join("Applications")], temp: vec![self.0.root.join("tmp")], compiler: None, now: SystemTime::now(), real: false, open: Vec::new() }
        }
        fn put(&self, path: &str, kb: usize) -> PathBuf {
            let p = self.0.root.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, vec![b'x'; kb * 1000]).unwrap();
            p
        }
        fn app(&self, name: &str, id: &str) {
            let p = self.put(&format!("Applications/{name}.app/Contents/Info.plist"), 0);
            fs::write(p, format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>")).unwrap();
        }
        fn has(&self, path: &str) -> bool {
            fs::symlink_metadata(self.0.root.join(path)).is_ok()
        }
        fn git(&self, project: &str, args: &[&str]) {
            assert!(Command::new("git").arg("-C").arg(self.0.root.join(project)).args(args).status().unwrap().success());
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0.root);
        }
    }

    #[test]
    fn cleans_only_what_can_be_rebuilt() {
        let t = Temp::new("clean");
        let p = "dev/personal/shop";
        t.put(&format!("{p}/node_modules/a/index.js"), 60_000);
        t.put(&format!("{p}/web/dist/app.js"), 60_000);
        t.put(&format!("{p}/docs/build/page.md"), 6000);
        t.put(&format!("{p}/half/build/source.rs"), 6000);
        t.put(&format!("{p}/.wrangler/state/db.sqlite"), 6000);
        fs::write(t.0.root.join(p).join(".gitignore"), "node_modules\n/web/dist\n.wrangler\n/half/build\n").unwrap();
        t.git(p, &["init", "-q"]);
        t.git(p, &["add", "."]);
        t.git(p, &["add", "-f", "half/build/source.rs"]);
        t.put("dev/personal/loose/node_modules/a.js", 6000);
        t.put(".npm/_cacache/blob", 6000);
        let read_only = t.put("go/pkg/mod/lib/file.go", 6000);
        fs::set_permissions(read_only.parent().unwrap(), fs::Permissions::from_mode(0o500)).unwrap();
        t.put("Movies/holiday.mov", 6000);
        std::os::unix::fs::symlink(t.0.root.join("Movies"), t.0.root.join("Library")).unwrap();

        let ids: Vec<String> = cleanable(&t.mac()).items.into_iter().map(|i| i.id).collect();
        let root = t.0.root.display();
        for want in [format!("build:{root}/{p}/node_modules"), format!("build:{root}/{p}/web/dist"), "cache:npm".into(), "cache:go".into()] {
            assert!(ids.contains(&want), "{want} missing from {ids:?}");
        }
        assert_eq!(ids.len(), 4, "tracked, unproven and data folders are left out: {ids:?}");

        let sneaky = [format!("build:{root}/{p}/docs/build"), format!("build:{root}/Movies"), "build:/".into()];
        let refused = clean(&t.mac(), &sneaky);
        assert_eq!((refused.freed, refused.failed.len()), (0, 3), "ids that were not offered do nothing");

        let done = clean(&t.mac(), &ids);
        assert!(done.failed.is_empty() && done.freed >= 132_000_000, "{:?} {}", done.failed, done.freed);
        for gone in [&format!("{p}/node_modules"), &format!("{p}/web/dist"), ".npm/_cacache", "go/pkg/mod"] {
            assert!(!t.has(gone), "{gone} should be gone");
        }
        for kept in [&format!("{p}/docs/build/page.md"), &format!("{p}/half/build/source.rs"), &format!("{p}/.wrangler/state/db.sqlite"), "dev/personal/loose/node_modules/a.js", "Movies/holiday.mov"] {
            assert!(t.has(kept), "{kept} must stay");
        }
    }

    #[test]
    fn never_follows_links_out() {
        let t = Temp::new("links");
        t.put("Movies/_cacache/holiday.mov", 6000);
        std::os::unix::fs::symlink(t.0.root.join("Movies"), t.0.root.join(".npm")).unwrap();
        let done = clean(&t.mac(), &["cache:npm".into()]);
        assert_eq!((done.freed, done.failed.len()), (0, 1));
        assert!(t.has("Movies/_cacache/holiday.mov"));
    }

    #[test]
    fn apps_go_to_the_trash_with_their_own_data_only() {
        let t = Temp::new("apps");
        t.app("Paint", "com.acme.paint");
        t.app("Paint Beta", "com.acme.paint.beta");
        t.app("OrbStack", "dev.kdrag0n.MacVirt");
        t.app("Brain", SELF);
        for f in ["Application Support/com.acme.paint/a", "Caches/com.acme.paint.helper/a", "Application Support/com.acme.paint.beta/a", "Application Support/Paint/a", "Application Support/com.acme.other/a", "Application Support/org.gone.tool/a", "Application Support/com.apple.thing/a", "Application Support/dev.kdrag0n.MacVirt/disk"] {
            t.put(&format!("Library/{f}"), 200);
        }
        t.put("Library/Preferences/com.acme.paint.plist", 1);
        let all = apps(&t.mac());
        let paint = all.apps.iter().find(|a| a.id == "com.acme.paint").unwrap();
        assert_eq!(paint.data.len(), 4, "{:?}", paint.data);
        let orb = all.apps.iter().find(|a| a.name == "OrbStack").unwrap();
        assert!(orb.data.is_empty() && orb.note.is_some(), "databases are never offered");
        assert_eq!(all.leftovers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["org.gone.tool"], "another app by the same maker is not a leftover");

        uninstall(&t.mac(), "com.acme.paint", true).unwrap();
        assert!(!t.has("Applications/Paint.app") && !t.has("Library/Application Support/com.acme.paint") && !t.has("Library/Preferences/com.acme.paint.plist"));
        assert!(t.has(".Trash/Paint.app") && t.has("Library/Application Support/com.acme.paint.beta/a") && t.has("Applications/Paint Beta.app"));
        uninstall(&t.mac(), "dev.kdrag0n.MacVirt", true).unwrap();
        assert!(t.has("Library/Application Support/dev.kdrag0n.MacVirt/disk"));
        assert!(uninstall(&t.mac(), SELF, false).is_err());
    }

    fn later(days: u64) -> SystemTime {
        SystemTime::now() + Duration::from_secs(days * DAY)
    }

    fn pick<'a>(items: &'a [Item], id: &str) -> &'a Item {
        items.iter().find(|i| i.id.ends_with(id)).unwrap_or_else(|| panic!("{id} missing from {:?}", items.iter().map(|i| &i.id).collect::<Vec<_>>()))
    }

    #[test]
    fn temporary_files_go_only_when_old_and_unused() {
        let t = Temp::new("temp");
        let me = fs::metadata(&t.0.root).unwrap().uid();
        let (open, closed) = ("11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222");
        fs::create_dir_all(t.0.root.join("dev/personal/my.shop")).unwrap();
        t.put(".claude/sessions/77.json", 0);
        fs::write(t.0.root.join(".claude/sessions/77.json"), format!("{{\"sessionId\":\"{open}\"}}")).unwrap();
        let group = t.0.root.join("dev/personal/my.shop").to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        for s in [open, closed] {
            t.put(&format!("tmp/claude-{me}/{group}/{s}/scratchpad/copy.bin"), 60_000);
        }
        t.put("tmp/render/frame.bin", 60_000);
        t.put("tmp/server/data.bin", 60_000);
        t.put("tmp/notes.txt", 6000);
        t.put("tmp/com.apple.thing/a", 60_000);
        t.put("Movies/holiday.mov", 60_000);
        std::os::unix::fs::symlink(t.0.root.join("Movies"), t.0.root.join("tmp/link")).unwrap();
        std::os::unix::fs::symlink(t.0.root.join("Movies"), t.0.root.join("tmp/render/link")).unwrap();

        let mut mac = t.mac();
        mac.open = vec![t.0.root.join("tmp/server/data.bin")];
        let today = cleanable(&mac).items;
        assert!(today.iter().all(|i| i.blocked.is_some() && !i.pick), "nothing from today is offered");
        assert_eq!(clean(&mac, &[pick(&today, "tmp/render").id.clone()]).freed, 0);

        mac.now = later(2);
        let soon = cleanable(&mac).items;
        assert!(pick(&soon, "tmp/render").blocked.is_none() && !pick(&soon, "tmp/render").pick, "two days old is offered, not preselected");

        mac.now = later(4);
        let items = cleanable(&mac).items;
        assert!(pick(&items, "tmp/render").pick && pick(&items, closed).pick && pick(&items, "temp:old").pick);
        assert_eq!(pick(&items, closed).name, "Claude Code scratch files: my.shop");
        assert!(pick(&items, open).blocked.as_deref().is_some_and(|b| b.contains("still open")));
        assert!(pick(&items, "tmp/server").blocked.is_some(), "a program has a file open in it");
        assert!(!items.iter().any(|i| i.id.contains("com.apple") || i.id.contains("link")));

        let mut ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        ids.push(format!("temp:{}", t.0.root.join("tmp").display()));
        let done = clean(&mac, &ids);
        assert!(done.freed >= 120_000_000 && done.failed.len() == 3, "the two in use and the made-up one are refused: {:?}", done.failed);
        for gone in ["tmp/render", "tmp/notes.txt", &format!("tmp/claude-{me}/{group}/{closed}")] {
            assert!(!t.has(gone), "{gone} should be gone");
        }
        for kept in ["tmp/server/data.bin", "tmp/com.apple.thing/a", "tmp/link", "Movies/holiday.mov", &format!("tmp/claude-{me}/{group}/{open}/scratchpad/copy.bin")] {
            assert!(t.has(kept), "{kept} must stay");
        }
        for outside in ["Movies/holiday.mov", "tmp", "tmp/link"] {
            assert!(scratch::delete_temp(&mac, &t.0.root.join(outside)).is_err(), "{outside}");
        }
    }

    #[test]
    fn unknown_use_counts_as_in_use() {
        let t = Temp::new("unknown");
        let none = InUse::failed("");
        t.put("tmp/render/frame.bin", 60_000);
        let mut mac = t.mac();
        mac.now = later(9);
        assert!(scratch::temporary(&mac, &none).iter().all(|i| i.blocked.is_some()));
        let named = InUse::now(&mac, &format!("node {}/server.js", t.0.root.join("tmp/render").display()));
        assert!(pick(&scratch::temporary(&mac, &named), "tmp/render").blocked.is_some(), "named on a command line");
    }

    #[test]
    fn counts_only_what_would_come_back() {
        let t = Temp::new("weigh");
        let big = t.put("a/big.bin", 20_000);
        assert!(weigh(&t.0.root.join("a")).bytes >= 20_000_000);
        fs::create_dir_all(t.0.root.join("b")).unwrap();
        fs::hard_link(&big, t.0.root.join("b/link.bin")).unwrap();
        assert_eq!(weigh(&t.0.root.join("b")).bytes, 0, "the other name keeps the space");
        assert!(weigh(&t.0.root).bytes >= 20_000_000, "both names are inside, so it would be freed");
        // macOS copies on the same disk share their space until one of them changes.
        assert!(Command::new("cp").arg("-c").arg(&big).arg(t.0.root.join("copy.bin")).status().unwrap().success());
        assert!(weigh(&t.0.root.join("copy.bin")).bytes < 1_000_000 && size(&t.0.root.join("copy.bin")) >= 20_000_000);
    }

    #[test]
    fn agents_keep_the_version_in_use() {
        let t = Temp::new("agents");
        let dir = ".local/share/claude/versions";
        for v in ["2.0.1", "2.0.2", "2.0.3"] {
            t.put(&format!("{dir}/{v}"), 7000);
            thread::sleep(Duration::from_millis(15));
        }
        fs::create_dir_all(t.0.root.join(".local/bin")).unwrap();
        std::os::unix::fs::symlink(t.0.root.join(dir).join("2.0.2"), t.0.root.join(".local/bin/claude")).unwrap();
        // Its link is missing, so nobody knows which one is in use.
        t.put(".grok/downloads/agent-1", 7000);
        t.put(".codex/log/old.log", 7000);
        t.put(".codex/sessions/2026/chat.jsonl", 7000);
        t.put(".claude/projects/x/chat.jsonl", 7000);
        assert!(!cleanable(&t.mac()).items.iter().any(|i| i.id == "agent:logs"), "fresh logs stay");
        let mut mac = t.mac();
        mac.now = later(4);
        let ids: Vec<String> = cleanable(&mac).items.into_iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(clean(&mac, &ids).failed.is_empty());
        assert!(!t.has(&format!("{dir}/2.0.1")) && t.has(&format!("{dir}/2.0.2")) && t.has(&format!("{dir}/2.0.3")), "a newer one may still be installing");
        assert!(!t.has(".codex/log/old.log") && t.has(".grok/downloads/agent-1"));
        assert!(t.has(".codex/sessions/2026/chat.jsonl") && t.has(".claude/projects/x/chat.jsonl"), "old chats are never offered");
    }

    #[test]
    fn finds_folders_no_app_owns() {
        let t = Temp::new("folders");
        t.app("Paint", "com.acme.paint");
        t.put(".local/bin/mixer", 1);
        for f in ["Application Support/Paint/a", "Application Support/Sketchy/a", "Application Support/mixer/a", "Application Support/CloudDocs/a", "Caches/sketchy-cli/a", "Caches/GeoServices/a"] {
            t.put(&format!("Library/{f}"), 6000);
        }
        let plist = |name: &str, program: &Path| {
            let p = t.put(&format!("Library/LaunchAgents/{name}.plist"), 0);
            fs::write(p, format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>ProgramArguments</key><array><string>{}</string></array></dict></plist>", program.display())).unwrap();
        };
        plist("me.gone", &t.0.root.join("gone/agent"));
        plist("me.here", &t.0.root.join(".local/bin/mixer"));
        plist("me.disk", Path::new("/Volumes/not-connected/agent"));

        let left: Vec<String> = apps(&t.mac()).leftovers.into_iter().map(|l| l.id).collect();
        assert_eq!(left, ["folder:Sketchy", "startup:me.gone"]);
        let caches: Vec<String> = cleanable(&t.mac()).items.into_iter().map(|i| i.id).collect();
        assert_eq!(caches, ["othercache:Library/Caches/sketchy-cli"]);
        let mut mac = t.mac();
        mac.open = vec![t.0.root.join("Library/Caches/sketchy-cli/a")];
        assert!(!clean(&mac, &caches).failed.is_empty() && t.has("Library/Caches/sketchy-cli/a"), "a program has it open");

        assert!(remove_leftovers(&t.mac(), &left).failed.is_empty());
        assert!(t.has(".Trash/Sketchy") && t.has(".Trash/me.gone.plist"), "leftovers go to the Trash");
        assert!(t.has("Library/LaunchAgents/me.here.plist") && t.has("Library/Application Support/Paint/a"));
    }

    #[test]
    fn small_build_folders_are_one_row() {
        let t = Temp::new("small");
        let p = "dev/personal/shop";
        for n in ["a", "b", "app/[slug]"] {
            t.put(&format!("{p}/{n}/dist/x.js"), 3000);
        }
        t.put(&format!("{p}/tool/dist/kept.js"), 3000);
        fs::write(t.0.root.join(p).join(".gitignore"), "dist\n").unwrap();
        t.git(p, &["init", "-q"]);
        t.git(p, &["add", "-f", "tool/dist/kept.js"]);
        // Another repository inside the project answers for itself.
        t.put(&format!("{p}/vendored/dist/source.js"), 3000);
        t.git(&format!("{p}/vendored"), &["init", "-q"]);
        let items = cleanable(&t.mac()).items;
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["builds:shop"]);
        assert!(items[0].name.contains("3 smaller"), "{}", items[0].name);
        assert!(clean(&t.mac(), &["builds:shop".into()]).failed.is_empty());
        assert!(!t.has(&format!("{p}/app/[slug]/dist")) && t.has(&format!("{p}/tool/dist/kept.js")) && t.has(&format!("{p}/vendored/dist/source.js")));
    }

    #[test]
    fn growth_compares_with_a_week_ago() {
        let t = Temp::new("growth");
        t.put("dev/personal/shop/video.bin", 80_000);
        assert!(overview(&t.0).now.is_none());
        let first = record(&t.mac()).unwrap();
        assert!(first.grown.is_none() && first.now.unwrap().kinds["projects"] >= 80_000_000);
        let now = chrono::Utc::now().timestamp();
        let old = |days: i64, bytes: u64| serde_json::to_string(&Snapshot { at: now - days * DAY as i64, total: 9, free: 5, kinds: [("projects".to_string(), bytes)].into(), places: [("personal/shop".to_string(), bytes)].into() }).unwrap();
        fs::write(t.0.data.join("storage.jsonl"), [old(20, 1), old(8, 20_000_000), old(2, 70_000_000)].join("\n")).unwrap();
        for _ in 0..2 {
            record(&t.mac()).unwrap();
        }
        assert_eq!(history(&t.0).len(), 4, "one measurement a day");
        let g = overview(&t.0).grown.unwrap();
        assert_eq!(g.since, now - 8 * DAY as i64);
        assert!(g.places[0].0 == "personal/shop" && g.places[0].1 >= 59_000_000, "{:?}", g.places);
    }

    #[test]
    fn reads_tool_output() {
        assert_eq!([parse_size("1.3GB"), parse_size("16.38kB"), parse_size("0B")], [1_300_000_000, 16_380, 0]);
        let ps = "/opt/homebrew/bin/node /x/bin/npm install\n/bin/bash /opt/homebrew/Library/Homebrew/brew.sh upgrade\n-zsh";
        assert!(busy(ps, &["npm"]) && busy(ps, &["/Homebrew/brew"]) && !busy(ps, &["cargo", "go"]));
        assert_eq!(plain("Group Containers", "HUAQ24HBR6.dev.orbstack"), "dev.orbstack");
        assert!(under("com.a.b.helper", "com.a.b") && !under("com.a.bc", "com.a.b"));
    }
}
