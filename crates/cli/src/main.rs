mod mcp;
mod watch;

use brain_core::{
    Area, Context, Home, Result, anyhow, bail, db, import, index, project,
    search::{self, Filter, MARK},
    storage::{self, Mac},
};
use std::{env, io, os::unix::process::CommandExt, path::Path, process::Command};

const HELP: &str = "brain: one shared memory for all your coding agents

  brain                         open the app
  brain search <words>          search everything
  brain projects                list projects
  brain clone <url> <work|personal> [name]
                                clone a repo into the right folder; it appears by itself
  brain folders                 where your notes, work and personal projects are
  brain folders <notes|work|personal> <folder>
                                use another folder for one of them
  brain status                  what is indexed, and whether the service is running
  brain storage                 what uses space and what grew (clean up in the app)
  brain storage list            what could be cleaned, without deleting anything
  brain reindex                 read everything again now
  brain import <export-folder> <export-name> <work|personal>/<project> [--mentions TEXT]
                                bring in a project from an agent-memory export

  brain serve                   the background service (started for you at login)
  brain mcp                     the agents' connection (started by each agent)";

fn main() {
    // Let `brain search x | head` end quietly.
    if let Err(e) = run()
        && e.downcast_ref::<io::Error>().is_none_or(|e| e.kind() != io::ErrorKind::BrokenPipe)
    {
        eprintln!("brain: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let home = match args.as_slice() {
        ["help" | "-h" | "--help"] => {
            println!("{HELP}");
            return Ok(());
        }
        ["version" | "-V" | "--version"] => {
            println!("brain {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => Home::load()?,
    };
    match args.as_slice() {
        [] | ["open"] => {
            let ok = Command::new("/usr/bin/open").args(["-b", "fyi.shesha.brain"]).status()?.success();
            if ok { Ok(()) } else { Err(anyhow!("the Brain app isn't installed")) }
        }
        ["serve"] => {
            stay_small();
            watch::run(&home)
        }
        ["mcp"] => {
            stay_small();
            mcp::Server::new(home).serve(io::stdin().lock(), io::stdout().lock())
        }
        ["search", words @ ..] if !words.is_empty() => {
            let c = db::open(&home)?;
            let all = [Area::Work, Area::Personal, Area::Global];
            for h in search::search(&c, &words.join(" "), &Filter { areas: &all, limit: 15, per_doc: 1, ..Default::default() })? {
                let d = &h.doc;
                println!("{}/{}  {}  {}  {}\n    {}", d.area, d.project, d.kind, d.date, d.title, h.snippet.replace(MARK, "").split_whitespace().collect::<Vec<_>>().join(" "));
            }
            Ok(())
        }
        ["projects"] => {
            let c = db::open(&home)?;
            for area in Area::PROJECTS {
                for p in project::known(&c, area)? {
                    println!("{area:<9} {:<16} {:<18} {} {}", p.name, p.branch, p.last_commit_date, p.stack.join(", "));
                }
            }
            Ok(())
        }
        ["clone", url, area, rest @ ..] => clone(&home, url, area, rest.first().copied()),
        ["folders", change @ ..] => {
            let home = match change {
                [] => home,
                [which, path] => home.set_folder(which, &env::current_dir()?.join(path))?,
                _ => bail!("use: brain folders <notes|work|personal> <folder>"),
            };
            for (name, dir) in [("notes", &home.vault), ("work", &home.work), ("personal", &home.personal)] {
                println!("{name:<9} {}", home.short(dir));
            }
            if !change.is_empty() {
                println!("Restart the service and your agents to use it:\n  launchctl kickstart -k gui/$(id -u)/fyi.shesha.brain");
            }
            Ok(())
        }
        ["status"] => status(&home),
        ["storage", "list"] => {
            let mac = Mac::new(&home);
            let mb = |b: u64| format!("{:.0} MB", b as f64 / 1e6);
            for i in storage::cleanable(&mac).items {
                println!("{:>9}  {} {}  ({})", mb(i.bytes), if i.blocked.is_some() { "in use  " } else if i.pick { "clean   " } else { "optional" }, i.name, i.blocked.unwrap_or(i.detail));
            }
            println!("leftovers:");
            for l in storage::apps(&mac).leftovers {
                println!("{:>9}  {}  ({})", mb(l.bytes), l.id, l.detail);
            }
            Ok(())
        }
        ["storage", rest @ ..] => {
            let o = storage::record(&Mac::new(&home))?;
            let Some(now) = o.now.filter(|_| rest != ["--record"]) else { return Ok(()) };
            let gb = |b: f64| format!("{:.1} GB", b / 1e9);
            println!("{} used, {} free", gb((now.total - now.free) as f64), gb(now.free as f64));
            now.kinds.iter().for_each(|(k, b)| println!("  {k:<10} {:>9}", gb(*b as f64)));
            let mut places: Vec<_> = now.places.iter().collect();
            places.sort_by_key(|(_, b)| std::cmp::Reverse(**b));
            println!("biggest:");
            places.iter().take(10).for_each(|(p, b)| println!("  {p:<26} {:>9}", gb(**b as f64)));
            if let Some(g) = o.grown.filter(|g| !g.places.is_empty()) {
                println!("grew since the last comparison:");
                g.places.iter().for_each(|(p, b)| println!("  {p:<26} {:>9}", gb(*b as f64)));
            }
            Ok(())
        }
        ["reindex"] => {
            let [notes, projects, sessions] = watch::everything(&home)?;
            println!("updated: {notes} notes, {projects} project documents, {sessions} live sessions");
            Ok(())
        }
        ["import", src, export, to, rest @ ..] => {
            let mentions = match rest {
                [] => None,
                ["--mentions", m] => Some(*m),
                _ => bail!("unknown option; see brain help"),
            };
            let (area, name) = to.split_once('/').and_then(|(a, p)| Some((Area::parse(a)?, p))).context("the target is work/<project> or personal/<project>")?;
            let r = import::run(&home, Path::new(src), export, area, name, mentions)?;
            println!("{to}: {} overview, {} memories, {} sessions; masked {} in {} file(s)", r.notes, r.memories, r.sessions, r.masked, r.masked_in.len());
            r.masked_in.iter().for_each(|f| println!("    masked in {f}"));
            index::vault(&db::open(&home)?, &home)?;
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

/// The service and the agents' connections stay open all day. By default macOS lets a program keep the memory
/// a big search used. Its setting for background programs doesn't, but only works from the start of a program.
fn stay_small() {
    const SETTING: &str = "MallocSpaceEfficient";
    if env::var_os(SETTING).is_none()
        && let Ok(me) = env::current_exe()
    {
        // Returns only if it failed, and then it simply carries on without the setting.
        _ = Command::new(me).args(env::args_os().skip(1)).env(SETTING, "1").exec();
    }
}

fn clone(home: &Home, url: &str, area: &str, name: Option<&str>) -> Result<()> {
    let area = Area::parse(area).context("say work or personal")?;
    let dir = home.dir(area).context("say work or personal")?;
    let name = name.unwrap_or_else(|| url.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or(url).trim_end_matches(".git"));
    if name.is_empty() || name.starts_with(['.', '-']) || name.contains('/') || url.starts_with('-') {
        bail!("that address or name can't be used");
    }
    let to = dir.join(name);
    if to.exists() {
        bail!("{} already exists", to.display());
    }
    if !Command::new("git").args(["clone", "--", url]).arg(&to).status()?.success() {
        bail!("clone failed");
    }
    index::project(&db::open(home)?, home, area, name)?;
    println!("Ready in {}", to.display());
    Ok(())
}

fn status(home: &Home) -> Result<()> {
    let c = db::open(home)?;
    let mut q = c.prepare("SELECT area, kind, count(*) FROM docs GROUP BY 1,2 ORDER BY 1,2")?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
    for r in rows {
        let (area, kind, n) = r?;
        println!("{area:<9} {kind:<8} {n}");
    }
    let running = std::fs::File::open(home.data.join("service.lock")).is_ok_and(|f| f.try_lock().is_err());
    println!("index {} MB, service {}", std::fs::metadata(db::file(home))?.len() / 1_048_576, if running { "running" } else { "not running" });
    Ok(())
}
