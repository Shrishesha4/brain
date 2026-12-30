//! The background service. It sleeps until macOS reports a file change, so idle costs nothing.
use brain_core::{Area, Context, Home, Result, bail, db, index, project::ignored, storage};
use notify::{Event, EventKind, RecursiveMode, Watcher, recommended_watcher};
use std::{
    collections::HashMap,
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{RecvTimeoutError, channel},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Change {
    /// Everything, because macOS dropped some events.
    All,
    /// A folder in the vault.
    Vault,
    Note(PathBuf),
    Project(Area, String),
    Session(PathBuf),
}

impl Change {
    /// How long to let things settle. Session logs grow constantly, so they wait longer.
    fn delay(&self) -> Duration {
        Duration::from_secs(if matches!(self, Change::Session(_)) { 60 } else { 2 })
    }
}

/// Decides whether a changed path matters. Runs for every file event, so it only looks at the name.
fn classify(home: &Home, path: &Path) -> Option<Change> {
    let is_md = path.extension().is_some_and(|e| e == "md");
    if let Ok(rest) = path.strip_prefix(&home.vault) {
        return match rest.starts_with(".history") {
            false if is_md => Some(Change::Note(path.into())),
            false if path.extension().is_none() => Some(Change::Vault),
            _ => None,
        };
    }
    if path.starts_with(&home.claude_logs) || path.starts_with(&home.codex_logs) {
        return path.extension().is_some_and(|e| e == "jsonl").then(|| Change::Session(path.into()));
    }
    let area = Area::PROJECTS.into_iter().find(|a| home.dir(*a).is_some_and(|d| path.starts_with(d)))?;
    let rest = path.strip_prefix(home.dir(area)?).ok()?;
    let mut parts = rest.components().map(|c| c.as_os_str().to_string_lossy());
    let name = parts.next()?.into_owned();
    if name.starts_with('.') {
        return None;
    }
    let inside: Vec<_> = parts.collect();
    let matters = match inside.first().map(|s| s.as_ref()) {
        None => true,
        Some(".git") => matches!(rest.file_name().and_then(|f| f.to_str()), Some("HEAD" | "packed-refs")),
        _ => is_md && !inside.iter().any(|p| ignored(p)),
    };
    matters.then_some(Change::Project(area, name))
}

pub fn run(home: &Home) -> Result<()> {
    fs::create_dir_all(&home.data)?;
    let lock = File::create(home.data.join("service.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => bail!("the brain service is already running"),
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }

    let (tx, rx) = channel();
    let known = home.clone();
    let mut watcher = recommended_watcher(move |e: notify::Result<Event>| {
        let Ok(e) = e else { return };
        if matches!(e.kind, EventKind::Access(_)) {
            return;
        }
        if e.need_rescan() {
            _ = tx.send(Change::All);
        }
        for c in e.paths.iter().filter_map(|p| classify(&known, p)) {
            _ = tx.send(c);
        }
    })?;
    // Start watching before the first read, so nothing changed in between is missed.
    for dir in [&home.vault, &home.work, &home.personal, &home.claude_logs, &home.codex_logs] {
        fs::create_dir_all(dir)?;
        watcher.watch(dir, RecursiveMode::Recursive).with_context(|| format!("cannot watch {}", dir.display()))?;
    }
    everything(home)?;
    measure_daily(home);

    let mut due: HashMap<Change, Instant> = HashMap::new();
    loop {
        // With nothing due it wakes once an hour, only to see whether a day has passed.
        let wait = due.values().min().map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
        let got = rx.recv_timeout(wait);
        match got {
            // The first change sets the time, so a steady stream can't postpone it for ever.
            Ok(c) => _ = due.entry(c.clone()).or_insert_with(|| Instant::now() + c.delay()),
            Err(RecvTimeoutError::Disconnected) => bail!("file watching stopped"),
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                let ready: Vec<Change> = due.iter().filter(|(_, t)| **t <= now).map(|(c, _)| c.clone()).collect();
                for c in ready {
                    due.remove(&c);
                    if let Err(e) = apply(home, &c) {
                        eprintln!("{c:?}: {e:#}");
                    }
                }
                measure_daily(home);
                db::drop_old(home);
            }
        }
    }
}

/// Measures storage once a day, in a separate process so its memory is given back.
fn measure_daily(home: &Home) {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    if now - storage::last_recorded(home) >= 20 * 3600
        && let Ok(me) = std::env::current_exe()
        && !Command::new(me).args(["storage", "--record"]).status().is_ok_and(|s| s.success())
    {
        eprintln!("could not measure storage");
    }
}

/// Opens the index only while there is work, so its memory is given back afterwards.
fn apply(home: &Home, change: &Change) -> Result<()> {
    let c = db::open(home)?;
    match change {
        Change::All => everything(home).map(|_| ()),
        Change::Note(path) => index::note(&c, home, path),
        Change::Vault => index::vault(&c, home).map(|_| ()),
        Change::Project(area, name) => index::project(&c, home, *area, name).map(|_| ()),
        Change::Session(path) if path.exists() => index::session(&c, home, path).map(|_| ()),
        Change::Session(_) => Ok(()),
    }
}

pub fn everything(home: &Home) -> Result<[usize; 3]> {
    let c = db::open(home)?;
    Ok([index::vault(&c, home)?, index::projects(&c, home)?, index::sessions(&c, home)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_useful_changes_wake_it() {
        let h = Home::at(Path::new("/tmp-none"));
        let hit = |p: &str| classify(&h, Path::new(p));
        let app = Some(Change::Project(Area::Personal, "app".into()));
        assert_eq!(hit("/tmp-none/dev/personal/app/docs/a.md"), app);
        assert_eq!(hit("/tmp-none/dev/personal/app/.git/HEAD"), app);
        assert_eq!(hit("/tmp-none/dev/personal/app/.git/logs/HEAD"), app);
        assert_eq!(hit("/tmp-none/dev/personal/app"), app);
        assert_eq!(hit("/tmp-none/dev/.brain/work/x/notes/a.md"), Some(Change::Note("/tmp-none/dev/.brain/work/x/notes/a.md".into())));
        assert_eq!(hit("/tmp-none/dev/.brain/work/x/notes"), Some(Change::Vault));
        for quiet in [
            "/tmp-none/dev/personal/app/src/main.rs",
            "/tmp-none/dev/personal/app/node_modules/x/README.md",
            "/tmp-none/dev/personal/app/.git/index",
            "/tmp-none/dev/personal/.DS_Store",
            "/tmp-none/dev/.brain/.history/global/a.md",
            "/tmp-none/elsewhere/a.md",
        ] {
            assert_eq!(hit(quiet), None, "{quiet}");
        }
    }
}
