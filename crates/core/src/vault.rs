//! The Markdown files. Overwriting or deleting always keeps the previous version in `.history`.
use crate::{Area, Context, Home, Result, bail, redact::redact};
use chrono::Local;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

/// Notes shared by every project in an area live under this name.
pub const SHARED: &str = "_shared";

pub fn folder(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "note" => "notes",
        "handoff" => "handoffs",
        "memory" => "memory",
        "session" => "sessions",
        _ => return None,
    })
}

/// What a file in the vault is, from where it sits.
pub fn describe(home: &Home, path: &Path) -> Option<(Area, String, &'static str)> {
    let parts: Vec<_> = path.strip_prefix(&home.vault).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    match parts.as_slice() {
        ["RULES.md"] => Some((Area::Global, String::new(), "rules")),
        ["global", _] => Some((Area::Global, String::new(), "note")),
        [area, project, dir, _] => {
            let area = Area::parse(area).filter(|a| *a != Area::Global)?;
            let kind = ["note", "handoff", "memory", "session"].into_iter().find(|k| folder(k) == Some(dir))?;
            Some((area, project.to_string(), kind))
        }
        _ => None,
    }
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 70 {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "untitled".into() } else { out }
}

fn dir_for(home: &Home, area: Area, project: &str, kind: &str) -> Result<PathBuf> {
    if area == Area::Global {
        return Ok(home.vault.join("global"));
    }
    // A project name comes from an agent or the app: it must be one plain folder name.
    let mut parts = Path::new(project).components();
    if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) {
        bail!("not a project name: {project:?}");
    }
    let folder = folder(kind).with_context(|| format!("cannot write a {kind}"))?;
    Ok(home.vault.join(area.as_str()).join(project).join(folder))
}

pub struct Saved {
    pub path: PathBuf,
    /// How many credentials were masked on the way in.
    pub masked: usize,
}

/// Creates a note or handoff. An existing one is only replaced when asked.
pub fn write(home: &Home, area: Area, project: &str, kind: &str, title: &str, body: &str, replace: bool) -> Result<Saved> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || body.trim().is_empty() {
        bail!("a title and some text are both needed");
    }
    let dir = dir_for(home, area, project, kind)?;
    let name = if kind == "handoff" { format!("{}-{}", Local::now().format("%Y-%m-%d-%H%M%S"), slug(&title)) } else { slug(&title) };
    let path = dir.join(format!("{name}.md"));
    if path.exists() && !replace {
        bail!("a note called {title:?} already exists; read it first, then save with replace set to true");
    }
    let body = body.trim();
    let text = if body.starts_with("# ") { format!("{body}\n") } else { format!("# {title}\n\n{body}\n") };
    save(home, &path, &text)
}

/// Saves the full text of a vault file that is allowed to change.
pub fn save(home: &Home, path: &Path, text: &str) -> Result<Saved> {
    match describe(home, path) {
        Some((_, _, "session")) => bail!("old sessions are read-only"),
        None => bail!("not a file in the notes folder"),
        Some(_) if path.extension().is_none_or(|e| e != "md") => bail!("notes must be .md files"),
        Some(_) => {}
    }
    let (text, masked) = redact(text);
    put(home, path, text.as_bytes())?;
    Ok(Saved { path: path.to_path_buf(), masked })
}

/// Writes in one step, so a crash or a reader never sees half a file.
pub(crate) fn put(home: &Home, path: &Path, bytes: &[u8]) -> Result<()> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    fs::create_dir_all(path.parent().context("no parent folder")?)?;
    keep(home, path)?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Takes a note out of the vault; it stays in `.history`.
pub fn remove(home: &Home, path: &Path) -> Result<()> {
    match describe(home, path) {
        Some((_, _, "rules")) => bail!("the rules file can't be deleted here"),
        Some(_) => {}
        None => bail!("not a file in the notes folder"),
    }
    keep(home, path)?;
    fs::remove_file(path)?;
    Ok(())
}

fn keep(home: &Home, path: &Path) -> Result<()> {
    let Ok(rest) = path.strip_prefix(&home.vault) else { bail!("not in the notes folder") };
    let mut to = home.vault.join(".history").join(rest).into_os_string();
    to.push(format!(".{}", Local::now().format("%Y%m%d-%H%M%S%.3f")));
    let to = PathBuf::from(to);
    fs::create_dir_all(to.parent().context("no parent folder")?)?;
    match fs::copy(path, &to) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
