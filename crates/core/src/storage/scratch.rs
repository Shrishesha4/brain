//! Space nobody looks after: temporary folders, what coding agents leave behind, old logs,
//! and Library folders that no installed app owns.
use super::*;
use std::collections::HashMap;

/// macOS clears temporary files itself after three days without use, so nothing newer is ever preselected.
const IDLE_DAYS: u64 = 3;
const TODAY: &str = "Changed in the last day, so it's left alone";

// ---------------------------------------------------------------- what deleting would really free

pub(super) struct Weight {
    pub bytes: u64,
    /// The last change to anything inside.
    pub newest: SystemTime,
}

/// Unlike `size`, this counts only what would come back. Copies made by macOS share their space with the
/// original (Brave keeps "133 GB" of them that take up nothing), and so do hard links from outside.
pub(super) fn weigh(path: &Path) -> Weight {
    let mut w = Weight { bytes: 0, newest: SystemTime::UNIX_EPOCH };
    let Ok(top) = fs::symlink_metadata(path) else { return w };
    let (mut links, mut todo): (HashMap<u64, u64>, _) = (HashMap::new(), vec![path.to_path_buf()]);
    while let Some(p) = todo.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.dev() != top.dev() {
            continue;
        }
        // Copying a file keeps its old date, but this one still says when it arrived here.
        w.newest = w.newest.max(SystemTime::UNIX_EPOCH + Duration::from_secs(m.ctime().max(0) as u64));
        if m.is_dir() {
            todo.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
            continue;
        }
        if m.nlink() > 1 {
            let seen = links.entry(m.ino()).or_default();
            *seen += 1;
            if *seen < m.nlink() {
                continue;
            }
        }
        w.bytes += if m.is_file() { unshared(&p, m.blocks() * 512) } else { m.blocks() * 512 };
    }
    w
}

/// The part of a file's space that no copy shares.
fn unshared(path: &Path, taken: u64) -> u64 {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, os::raw::{c_char, c_int, c_uint, c_void}};
    #[repr(C)]
    struct Ask {
        count: u16,
        reserved: u16,
        groups: [u32; 5],
    }
    #[repr(C, packed(4))]
    struct Reply {
        length: u32,
        bytes: i64,
    }
    unsafe extern "C" {
        fn getattrlist(path: *const c_char, ask: *const c_void, reply: *mut c_void, size: usize, options: c_uint) -> c_int;
    }
    const PRIVATE_SIZE: u32 = 0x8;
    const DONT_FOLLOW_LINKS: c_uint = 0x1;
    const EXTENDED: c_uint = 0x20;
    if taken == 0 {
        return 0;
    }
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return taken };
    let ask = Ask { count: 5, reserved: 0, groups: [0, 0, 0, 0, PRIVATE_SIZE] };
    let mut reply = Reply { length: 0, bytes: 0 };
    // SAFETY: both structs match what getattrlist(2) documents for this one attribute, and the reply's size is passed along.
    let failed = unsafe { getattrlist(name.as_ptr(), (&raw const ask).cast(), (&raw mut reply).cast(), size_of::<Reply>(), DONT_FOLLOW_LINKS | EXTENDED) } != 0;
    if failed || (reply.length as usize) < size_of::<Reply>() { taken } else { (reply.bytes.max(0) as u64).min(taken) }
}

// ---------------------------------------------------------------- what is in use

/// Files open in any program, and every program's command line.
pub(super) struct InUse {
    /// None when macOS didn't say. Then everything counts as in use.
    open: Option<HashSet<PathBuf>>,
    commands: String,
}

impl InUse {
    pub fn now(mac: &Mac, commands: &str) -> InUse {
        let uid = owner_of(&mac.home.root).to_string();
        let open = if mac.real {
            mac.run("lsof", &["-n", "-P", "-u", &uid, "-Fn"], 20).map(|t| t.lines().filter_map(|l| l.strip_prefix("n/")).map(|p| plain_root(Path::new(&format!("/{p}")))).collect())
        } else {
            Some(mac.open.iter().cloned().collect())
        };
        InUse { open, commands: commands.into() }
    }

    #[cfg(test)]
    pub fn failed(commands: &str) -> InUse {
        InUse { open: None, commands: commands.into() }
    }

    pub fn has(&self, path: &Path) -> bool {
        let short = path.strip_prefix("/private").map(|p| Path::new("/").join(p));
        let named = |p: &Path| self.commands.contains(&*p.to_string_lossy());
        self.open.as_ref().is_none_or(|o| o.iter().any(|f| f.starts_with(path))) || named(path) || short.is_ok_and(|p| named(&p))
    }
}

/// `/tmp` and `/var` are links into `/private`. Programs report either name.
fn plain_root(p: &Path) -> PathBuf {
    if p.starts_with("/tmp") || p.starts_with("/var") { Path::new("/private").join(p.strip_prefix("/").unwrap_or(p)) } else { p.into() }
}

fn owner_of(p: &Path) -> u32 {
    fs::symlink_metadata(p).map_or(u32::MAX, |m| m.uid())
}

/// Claude Code sessions that are open right now, by id. None if one is running that can't be named.
fn open_sessions(mac: &Mac) -> Option<HashSet<String>> {
    let dir = mac.home.root.join(".claude/sessions");
    let files = names(&dir).into_iter().filter(|n| n.ends_with(".json"));
    files.map(|n| serde_json::from_str::<serde_json::Value>(&fs::read_to_string(dir.join(n)).ok()?).ok()?["sessionId"].as_str().map(str::to_string)).collect()
}

// ---------------------------------------------------------------- temporary files

struct Found {
    path: PathBuf,
    name: String,
    blocked: Option<String>,
}

pub(super) fn temporary(mac: &Mac, used: &InUse) -> Vec<Item> {
    let me = owner_of(&mac.home.root);
    let mut found = Vec::new();
    for root in &mac.temp {
        for n in names(root) {
            let path = root.join(&n);
            let Ok(m) = fs::symlink_metadata(&path) else { continue };
            // Sockets, links and other people's files are not ours to judge.
            if n.starts_with("com.apple.") || n.starts_with('.') || n == "TemporaryItems" || m.uid() != me || !(m.is_dir() || m.is_file()) {
                continue;
            }
            if m.is_dir() && n == format!("claude-{me}") { claude(mac, used, &path, &mut found) } else { found.push(Found { path, name: n, blocked: None }) }
        }
    }
    let weights = each(&found, |f| weigh(&f.path));
    let mut out = Vec::new();
    // Everything small goes into one of three rows: old, recent and not to be touched.
    let mut small: [(Vec<PathBuf>, u64); 3] = Default::default();
    for (f, w) in found.into_iter().zip(weights) {
        let idle = mac.idle_days(w.newest);
        let blocked = f.blocked.or_else(|| used.has(&f.path).then(|| "In use right now".into())).or_else(|| (idle == 0).then(|| TODAY.into()));
        if w.bytes < SMALL {
            let row = &mut small[if blocked.is_some() { 2 } else { usize::from(idle < IDLE_DAYS) }];
            row.0.push(f.path);
            row.1 += w.bytes;
            continue;
        }
        out.push(Item {
            id: format!("temp:{}", f.path.display()),
            group: Group::Temp,
            name: f.name,
            detail: format!("Untouched for {}", days(idle)),
            bytes: w.bytes,
            pick: blocked.is_none() && idle >= IDLE_DAYS,
            blocked,
            act: Act::Temp(vec![f.path]),
        });
    }
    let rows = [("old", format!("Untouched for {IDLE_DAYS} days or more")), ("recent", "Untouched for a day or two".into()), ("busy", "Still open, or changed in the last day".into())];
    for ((id, detail), (paths, bytes)) in rows.into_iter().zip(small).filter(|(_, row)| !row.0.is_empty()) {
        out.push(Item {
            id: format!("temp:{id}"),
            group: Group::Temp,
            name: format!("{} smaller temporary items", paths.len()),
            blocked: (id == "busy").then(|| detail.clone()),
            detail,
            bytes,
            pick: id == "old",
            act: Act::Temp(paths),
        });
    }
    out
}

/// Claude Code keeps a scratch folder for every session, sorted by the folder the session was started in.
fn claude(mac: &Mac, used: &InUse, dir: &Path, found: &mut Vec<Found>) {
    let encode = |p: &Path| p.to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let projects: HashMap<String, String> =
        Area::PROJECTS.into_iter().filter_map(|a| Some((a, mac.home.dir(a)?))).flat_map(|(a, d)| crate::project::folders(mac.home, a).into_iter().map(move |n| (encode(&d.join(&n)), n))).collect();
    let home = encode(&mac.home.root);
    let open = open_sessions(mac);
    let running = busy(&used.commands, &["claude"]);
    for group in names(dir) {
        for n in names(&dir.join(&group)) {
            let path = dir.join(&group).join(&n);
            if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let session = n.len() == 36 && n.matches('-').count() == 4;
            let place = projects.get(&group).cloned().unwrap_or_else(|| group.strip_prefix(&home).unwrap_or(&group).trim_matches('-').to_string());
            let blocked = match &open {
                Some(open) if session => open.contains(&n).then(|| "This session is still open".to_string()),
                // Shared by every session, so only safe when none is running.
                _ => running.then(|| "Claude Code is running".to_string()),
            };
            found.push(Found { path, name: if place.is_empty() || !session { "Claude Code scratch files".into() } else { format!("Claude Code scratch files: {place}") }, blocked });
        }
    }
}

pub(super) fn days(n: u64) -> String {
    format!("{n} day{}", if n == 1 { "" } else { "s" })
}

/// Deletes one entry of a temporary folder, or macOS's compiler cache. Never the folder itself.
pub(super) fn delete_temp(mac: &Mac, path: &Path) -> Result<()> {
    let Ok(m) = fs::symlink_metadata(path) else { return Ok(()) };
    let inside = mac.temp.iter().any(|r| path != r && path.starts_with(r)) || mac.compiler.as_deref() == Some(path);
    let parent = path.parent().context("no parent folder")?;
    if !inside || !(m.is_dir() || m.is_file()) || m.uid() != owner_of(&mac.home.root) || parent.canonicalize()? != parent {
        bail!("not a plain temporary file, left alone");
    }
    remove_all(path, m.is_dir())
}

// ---------------------------------------------------------------- coding agents and logs

/// (name, where its versions are, the link to the one in use)
const VERSIONS: &[(&str, &str, &str)] = &[
    ("Claude Code", ".local/share/claude/versions", ".local/bin/claude"),
    ("Codex", ".codex/packages/standalone/releases", ".codex/packages/standalone/current"),
    ("Grok", ".grok/downloads", ".grok/bin/agent-host"),
];

const LOGS: &[&str] = &[".t3/userdata/logs", ".claude/debug", ".codex/log", ".grok/logs", ".gemini/antigravity-cli/log", ".gemini/antigravity-cli/crashes", ".local/share/opencode/log", ".orbstack/log", "Library/Logs"];

pub(super) fn agents(mac: &Mac, used: &InUse) -> Vec<Item> {
    let root = &mac.home.root;
    let mut out = Vec::new();
    let mut add = |id: &str, name: String, detail: String, paths: Vec<PathBuf>| {
        if !paths.is_empty() {
            out.push(Item { id: id.into(), group: Group::Agents, name, detail, bytes: 0, pick: true, blocked: None, act: Act::Delete(paths) });
        }
    };
    let changed = |p: &Path| modified(p).unwrap_or(mac.now);
    for (name, dir, link) in VERSIONS {
        let dir = root.join(dir);
        // Without knowing which version is in use, offer none.
        let Some(current) = root.join(link).canonicalize().ok().and_then(|c| Some(dir.join(c.strip_prefix(&dir).ok()?.components().next()?))) else { continue };
        // One that is newer than the current version may be an update that is still being installed.
        let old: Vec<PathBuf> = names(&dir).into_iter().filter(|n| !n.starts_with('.')).map(|n| dir.join(n)).filter(|p| *p != current && changed(p) <= changed(&current) && !used.has(p)).collect();
        add(&format!("agent:versions:{name}"), format!("Old {name} versions"), "Replaced by an update".into(), old);
    }
    let bin = root.join(".local/bin");
    let old = names(&bin).into_iter().filter(|n| n.starts_with("agy.") && n.ends_with(".old")).map(|n| bin.join(n)).filter(|p| !used.has(p)).collect();
    add("agent:versions:Antigravity", "Old Antigravity versions".into(), "Replaced by an update".into(), old);

    let mut logs = Vec::new();
    let mut todo: Vec<PathBuf> = LOGS.iter().map(|d| root.join(d)).collect();
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                todo.push(e.path());
            } else if m.is_file() && mac.idle_days(m.modified().unwrap_or(mac.now)) >= IDLE_DAYS && !used.has(&e.path()) {
                logs.push(e.path());
            }
        }
    }
    add("agent:logs", "Old logs and crash reports".into(), format!("From your agents and apps, untouched for {IDLE_DAYS} days or more"), logs);
    out
}

// ---------------------------------------------------------------- Library folders no app owns

/// Folders of macOS itself that don't start with "com.apple.".
const MACOS: &[&str] = &[
    "AddressBook", "AMSDataMigratorTool", "Animoji", "App Store", "Assistant", "Automator", "Baseband", "CallHistoryDB", "CallHistoryTransactions", "Categories", "CloudDocs", "CloudKit", "ColorSync", "CrashReporter",
    "DiagnosticReports", "DifferentialPrivacy", "DiskImages", "Dock", "FaceTime", "FamilyCircle", "familycircled", "FileProvider", "GameKit", "GeoServices", "homeenergyd", "icdd", "iCloud", "iLifeMediaBrowser",
    "INSTALLATION", "IntelligenceFlow", "JetPackResourceBundles", "Knowledge", "locationaccessstored", "MobileSync", "Music", "networkserviceproxy", "PassKit", "PrivacyPreservingMeasurement", "Quick Look", "SiriTTSService",
    "Sync Services", "SyncServices", "TrustedPeersHelper", "videosubscriptionsd",
];

fn of_macos(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("com.apple.") || MACOS.contains(&name)
}

/// Caches of command-line tools and removed apps. A cache is always safe to lose, but not always quick to refill.
pub(super) fn unowned_caches(mac: &Mac, installed: &[Installed], used: &InUse) -> Vec<Item> {
    let ours: Vec<&str> = CACHES.iter().flat_map(|c| c.2).chain(ALIASES.iter().flat_map(|a| a.1)).copied().collect();
    let dirs = [("Library/Caches", true), (".cache", false)];
    let mut out = Vec::new();
    for (dir, library) in dirs {
        for n in names(&mac.home.root.join(dir)) {
            let rel = format!("{dir}/{n}");
            let known = ours.iter().any(|d| *d == rel || d.starts_with(&format!("{rel}/"))) || (library && (of_macos(&n) || owner(installed, "Caches", &n).is_some()));
            let path = mac.home.root.join(&rel);
            if known || n.starts_with('.') || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            out.push(Item {
                id: format!("othercache:{rel}"),
                group: Group::Apps,
                name: format!("{n} cache"),
                detail: "Not from an installed app. Whatever made it fills it again if needed".into(),
                bytes: 0,
                pick: false,
                blocked: used.has(&path).then(|| "In use right now".into()),
                act: Act::Delete(vec![path]),
            });
        }
    }
    out
}

/// Folders with an ordinary name, such as "Figma", that match no app or command-line tool.
pub(super) fn folders(mac: &Mac, installed: &[Installed], programs: &HashSet<String>) -> Vec<Leftover> {
    let ours: Vec<&str> = CACHES.iter().flat_map(|c| c.2).chain(ALIASES.iter().flat_map(|a| a.1)).copied().collect();
    let known = |n: &str| {
        let l = n.to_ascii_lowercase();
        programs.contains(&l) || installed.iter().any(|a| a.name.to_ascii_lowercase().contains(&l) || l.contains(&a.name.to_ascii_lowercase()) || a.id.to_ascii_lowercase().split('.').any(|p| p == l))
    };
    let dir = mac.library("Application Support");
    let list: Vec<String> = names(&dir)
        .into_iter()
        // Names with dots are app ids, which `leftovers` checks.
        .filter(|n| !of_macos(n) && n.split('.').count() < 3 && !known(n) && !ours.iter().any(|d| d.starts_with(&format!("Library/Application Support/{n}"))))
        .filter(|n| fs::symlink_metadata(dir.join(n)).is_ok_and(|m| m.is_dir()))
        .collect();
    let mut out = each(&list, |n| {
        let w = weigh(&dir.join(n));
        Leftover { id: format!("folder:{n}"), detail: format!("No installed app has this name. Last changed {}", day(w.newest)), parts: vec![Part { path: dir.join(n), bytes: w.bytes }], bytes: w.bytes }
    });
    out.retain(|l| l.bytes >= MB);
    out
}

/// Programs macOS is told to start at login that no longer exist.
pub(super) fn startup(mac: &Mac) -> Vec<Leftover> {
    let dir = mac.library("LaunchAgents");
    let files: Vec<PathBuf> = names(&dir).into_iter().filter(|n| n.ends_with(".plist")).map(|n| dir.join(n)).collect();
    let found = each(&files, |p| {
        let v: serde_json::Value = serde_json::from_str(&run("plutil", &["-convert", "json", "-o", "-", "--", &p.to_string_lossy()], 5)?).ok()?;
        let program = v["Program"].as_str().or_else(|| v["ProgramArguments"][0].as_str())?.to_string();
        // A disk that isn't connected is not a missing program.
        let gone = program.starts_with('/') && !program.starts_with("/Volumes/") && !Path::new(&program).exists();
        gone.then(|| Leftover { id: format!("startup:{}", p.file_stem().unwrap_or_default().to_string_lossy()), detail: format!("Starts at login, but its program is gone: {program}"), parts: vec![Part { path: p.clone(), bytes: size(p) }], bytes: size(p) })
    });
    found.into_iter().flatten().collect()
}
