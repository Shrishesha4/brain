//! Keeps the search index in step with the vault, the projects and live agent sessions.
use crate::{
    Area, Home, Result,
    db::{self, MAX_SEQ, first_chunk},
    project,
    redact::redact,
    vault,
};
use chrono::{DateTime, Local};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Bigger Markdown files in a project are data, not documentation.
const MAX_DOC: u64 = 400 * 1024;
const MAX_LINE: usize = 32 * 1024 * 1024;

pub struct NewDoc<'a> {
    pub path: &'a str,
    pub area: Area,
    pub project: &'a str,
    pub kind: &'a str,
    pub title: &'a str,
    pub date: &'a str,
    pub mtime: i64,
    pub size: i64,
}

fn upsert(tx: &Transaction, d: &NewDoc, pos: i64) -> Result<i64> {
    Ok(tx.query_row(
        "INSERT INTO docs(path,area,project,kind,title,date,mtime,size,pos) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(path) DO UPDATE SET area=?2,project=?3,kind=?4,title=?5,date=?6,mtime=?7,size=?8,pos=?9 RETURNING id",
        params![d.path, d.area.as_str(), d.project, d.kind, d.title, d.date, d.mtime, d.size, pos],
        |r| r.get(0),
    )?)
}

/// Adds passages after the ones the document already has.
fn append(tx: &Transaction, id: i64, kind: &str, title: &str, text: &str) -> Result<()> {
    let first = first_chunk(id, kind);
    let end = first + MAX_SEQ;
    let next: i64 = tx.prepare_cached("SELECT coalesce(max(id)+1,?1) FROM chunks WHERE id>=?1 AND id<?2")?.query_row([first, end], |r| r.get(0))?;
    let mut q = tx.prepare_cached("INSERT INTO chunks(id,title,text) VALUES(?1,?2,?3)")?;
    for (id, piece) in (next..end).zip(pieces(text)) {
        q.execute(params![id, title, piece])?;
    }
    Ok(())
}

fn clear(tx: &Transaction, id: i64) -> Result<()> {
    let mut q = tx.prepare_cached("DELETE FROM chunks WHERE id>=?1 AND id<?2")?;
    for kind in ["session", "note"] {
        let first = first_chunk(id, kind);
        q.execute([first, first + MAX_SEQ])?;
    }
    Ok(())
}

/// Replaces a document's text. Masks credentials itself, so nothing can be indexed unmasked.
pub fn put(c: &Connection, d: &NewDoc, text: &str) -> Result<i64> {
    let text = redact(text).0;
    let title = redact(d.title).0;
    let tx = c.unchecked_transaction()?;
    let id = upsert(&tx, &NewDoc { title: &title, ..*d }, 0)?;
    clear(&tx, id)?;
    append(&tx, id, d.kind, &title, &text)?;
    tx.commit()?;
    Ok(id)
}

pub fn drop_doc(c: &Connection, id: i64) -> Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM docs WHERE id=?1", [id])?;
    clear(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Splits text into passages of about 2 KB, at blank lines where possible. Joined, they equal the input.
fn pieces(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut at) = (Vec::new(), 0, 0);
    for line in text.split_inclusive('\n') {
        at += line.len();
        let len = at - start;
        if len >= 2400 || (len >= 1400 && line.trim().is_empty()) {
            while at - start > 4000 {
                let cut = text.floor_char_boundary(start + 3000);
                out.push(&text[start..cut]);
                start = cut;
            }
            out.push(&text[start..at]);
            start = at;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn stamp(m: &Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

fn day(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms).map_or_else(String::new, |t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
}

/// `2026-12-23-…` or `2026-12-23_…` at the start of a file name.
fn named_day(name: &str) -> Option<String> {
    let d = name.get(..10)?;
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?;
    let time = name.get(11..15).filter(|t| t.bytes().all(|b| b.is_ascii_digit()));
    Some(time.map_or_else(|| d.to_string(), |t| format!("{d} {}:{}", &t[..2], &t[2..])))
}

pub fn title_of(text: &str, name: &str) -> String {
    let heading = text.lines().take(40).find_map(|l| l.strip_prefix("# ")).map(str::trim).filter(|t| !t.is_empty());
    let t = heading.map_or_else(|| name.trim_end_matches(".md").replace(['-', '_'], " "), |t| t.trim_matches(['*', '`']).to_string());
    t.chars().take(160).collect()
}

fn unchanged(c: &Connection, path: &str, m: &Metadata) -> Result<bool> {
    let old: Option<(i64, i64)> = c.prepare_cached("SELECT mtime,size FROM docs WHERE path=?1")?.query_row([path], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(old == Some((stamp(m), m.len() as i64)))
}

fn file(c: &Connection, path: &Path, area: Area, project: &str, kind: &str, title: Option<&str>) -> Result<bool> {
    let key = path.to_string_lossy();
    let Ok(m) = fs::symlink_metadata(path) else { return Ok(false) };
    // Following a link could pull in a file from outside the project.
    if !m.is_file() || unchanged(c, &key, &m)? {
        return Ok(false);
    }
    // It may have been moved a moment ago. The next pass sees where it went.
    let Ok(bytes) = fs::read(path) else { return Ok(false) };
    let text = String::from_utf8_lossy(&bytes);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let found = title.map_or_else(|| title_of(&text, &name), str::to_string);
    let date = named_day(&name).unwrap_or_else(|| day(stamp(&m)));
    put(c, &NewDoc { path: &key, area, project, kind, title: &found, date: &date, mtime: stamp(&m), size: m.len() as i64 }, &text)?;
    Ok(true)
}

pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if t.is_dir() {
            walk(&e.path(), out);
        } else if t.is_file() && e.path().extension().is_some_and(|x| x == "md") {
            out.push(e.path());
        }
    }
}

/// Removes index entries whose file is gone.
fn prune(c: &Connection, sql: &str, args: &[&str], keep: &HashSet<String>) -> Result<()> {
    let gone: Vec<i64> = {
        let mut q = c.prepare(sql)?;
        let rows = q.query_map(rusqlite::params_from_iter(args), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|(_, p)| !keep.contains(p)).map(|(id, _)| id).collect()
    };
    gone.into_iter().try_for_each(|id| drop_doc(c, id))
}

/// Reads the vault. Returns how many files were new or changed.
pub fn vault(c: &Connection, home: &Home) -> Result<usize> {
    let mut files = Vec::new();
    walk(&home.vault, &mut files);
    let mut keep = HashSet::new();
    let mut n = 0;
    for f in files {
        let Some((area, project, kind)) = vault::describe(home, &f) else { continue };
        keep.insert(f.to_string_lossy().into_owned());
        n += usize::from(file(c, &f, area, &project, kind, None)?);
    }
    // "0" is the character after "/", so this is everything inside the folder.
    let (from, to) = (format!("{}/", home.vault.display()), format!("{}0", home.vault.display()));
    prune(c, "SELECT id,path FROM docs WHERE path>?1 AND path<?2", &[&from, &to], &keep)?;
    Ok(n)
}

/// Brings one vault file up to date after it was written, changed or removed, without looking at the others.
pub fn note(c: &Connection, home: &Home, path: &Path) -> Result<()> {
    let hidden = path.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.'));
    let Some((area, project, kind)) = vault::describe(home, path).filter(|_| !hidden) else { return Ok(()) };
    if path.is_file() {
        return file(c, path, area, &project, kind, None).map(|_| ());
    }
    db::by_path(c, path)?.map_or(Ok(()), |d| drop_doc(c, d.id))
}

/// Reads one project's documentation, history and to-dos.
pub fn project(c: &Connection, home: &Home, area: Area, name: &str) -> Result<usize> {
    let Some(root) = home.dir(area).map(|d| d.join(name)) else { return Ok(0) };
    if name.starts_with('.') || !root.is_dir() {
        return forget(c, area, name).map(|()| 0);
    }
    let mut keep = HashSet::new();
    let mut n = 0;
    for rel in project::docs(&root) {
        let path = root.join(&rel);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_DOC) {
            continue;
        }
        keep.insert(path.to_string_lossy().into_owned());
        // READMEs repeat, so a project document is named by its place in the project.
        n += usize::from(file(c, &path, area, name, "doc", Some(&rel))?);
    }

    let info = project::scan(area, name, &root);
    let old: Option<String> = c.query_row("SELECT head FROM projects WHERE area=?1 AND name=?2", [area.as_str(), name], |r| r.get(0)).optional()?;
    let made = [("commit", "commits", "Recent commits"), ("todo", "todos", "Open to-dos in the code")];
    for (kind, key, title) in made {
        let path = format!("git:{area}/{name}/{key}");
        keep.insert(path.clone());
        if old.as_deref() == Some(info.head.as_str()) {
            continue;
        }
        let text = if kind == "commit" { project::commits(&root) } else { project::todos(&root) };
        put(c, &NewDoc { path: &path, area, project: name, kind, title, date: &info.last_commit_date, mtime: 0, size: text.len() as i64 }, &text)?;
        n += 1;
    }
    c.execute(
        "INSERT INTO projects(area,name,head,info) VALUES(?1,?2,?3,?4) ON CONFLICT(area,name) DO UPDATE SET head=?3,info=?4",
        params![area.as_str(), name, info.head, serde_json::to_string(&info)?],
    )?;
    prune(c, "SELECT id,path FROM docs WHERE area=?1 AND project=?2 AND kind IN ('doc','commit','todo')", &[area.as_str(), name], &keep)?;
    Ok(n)
}

/// The project folder is gone. Its notes and sessions stay.
fn forget(c: &Connection, area: Area, name: &str) -> Result<()> {
    c.execute("DELETE FROM projects WHERE area=?1 AND name=?2", [area.as_str(), name])?;
    prune(c, "SELECT id,path FROM docs WHERE area=?1 AND project=?2 AND kind IN ('doc','commit','todo')", &[area.as_str(), name], &HashSet::new())
}

pub fn projects(c: &Connection, home: &Home) -> Result<usize> {
    let mut n = 0;
    for area in Area::PROJECTS {
        let mut names: HashSet<String> = project::folders(home, area).into_iter().collect();
        names.extend(project::known(c, area)?.into_iter().map(|p| p.name));
        for name in names {
            n += project(c, home, area, &name)?;
        }
    }
    Ok(n)
}

pub fn sessions(c: &Connection, home: &Home) -> Result<usize> {
    let mut files = Vec::new();
    for e in fs::read_dir(&home.claude_logs).into_iter().flatten().flatten() {
        files.extend(fs::read_dir(e.path()).into_iter().flatten().flatten().map(|f| f.path()));
    }
    let mut dirs = vec![(home.codex_logs.clone(), 0)];
    while let Some((d, depth)) = dirs.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() && depth < 4 { dirs.push((e.path(), depth + 1)) } else { files.push(e.path()) }
        }
    }
    files.retain(|f| f.extension().is_some_and(|x| x == "jsonl"));
    // Oldest first: later ids count as newer when a search has too many matches to score.
    files.sort_by_cached_key(|f| fs::metadata(f).map_or(0, |m| stamp(&m)));
    let mut n = 0;
    for f in &files {
        n += usize::from(session(c, home, f)?);
    }
    Ok(n)
}

/// Adds whatever is new in a live Claude Code or Codex session log. Only sessions started inside
/// the work or personal folder are read. A log that is later deleted stays searchable.
pub fn session(c: &Connection, home: &Home, path: &Path) -> Result<bool> {
    let Ok(m) = fs::metadata(path) else { return Ok(false) };
    let key = path.to_string_lossy().into_owned();
    let old: Option<(i64, i64, String)> =
        c.query_row("SELECT id,pos,title FROM docs WHERE path=?1", [&key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let from = match &old {
        Some((_, pos, _)) if *pos as u64 == m.len() => return Ok(false),
        Some((_, pos, _)) if (*pos as u64) < m.len() => *pos as u64,
        _ => 0,
    };
    let Ok(file) = File::open(path) else { return Ok(false) };
    let mut r = BufReader::with_capacity(256 << 10, file);
    let Some((area, project)) = started_in(&mut r)?.and_then(|cwd| home.locate(Path::new(&cwd))) else { return Ok(false) };
    let project = project.unwrap_or_else(|| vault::SHARED.into());
    r.seek(SeekFrom::Start(from))?;

    let (mut line, mut pos, mut text) = (Vec::new(), from, String::new());
    let mut title = old.as_ref().filter(|_| from > 0).map(|o| o.2.clone()).filter(|t| t != "Session");
    loop {
        line.clear();
        let n = r.read_until(b'\n', &mut line)?;
        // A line still being written is left for next time.
        if n == 0 || line.last() != Some(&b'\n') {
            break;
        }
        pos += n as u64;
        if n > MAX_LINE {
            continue;
        }
        let Some((who, said)) = serde_json::from_slice(&line).ok().and_then(|v| message(&v)) else { continue };
        if title.is_none() && who == "user" {
            title = said.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('<')).map(|l| l.chars().take(110).collect());
        }
        text.push_str(&format!("## {who}\n\n{}\n\n", said.trim()));
        if line.capacity() > 1 << 20 {
            line = Vec::new();
        }
    }
    let title = title.unwrap_or_else(|| "Session".into());
    let (title, text) = (redact(&title).0.into_owned(), redact(&text).0.into_owned());
    let tx = c.unchecked_transaction()?;
    let date = day(stamp(&m));
    let d = NewDoc { path: &key, area, project: &project, kind: "session", title: &title, date: &date, mtime: stamp(&m), size: m.len() as i64 };
    let id = upsert(&tx, &d, pos as i64)?;
    if from == 0 {
        clear(&tx, id)?;
    }
    append(&tx, id, d.kind, &title, &text)?;
    tx.commit()?;
    Ok(true)
}

/// The folder a session was started in, from the first lines of its log.
fn started_in(r: &mut impl BufRead) -> Result<Option<String>> {
    for line in r.lines().take(25) {
        let Some(v) = line.ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { continue };
        if let Some(cwd) = v["cwd"].as_str().or_else(|| v["payload"]["cwd"].as_str()) {
            return Ok(Some(cwd.to_string()));
        }
    }
    Ok(None)
}

/// What the person or the assistant said. Tool calls, tool output and reasoning are left out.
fn message(v: &Value) -> Option<(&'static str, String)> {
    let m = match v["type"].as_str()? {
        "user" | "assistant" if v["isMeta"] != true && v["isSidechain"] != true => &v["message"],
        "response_item" if v["payload"]["type"] == "message" => &v["payload"],
        _ => return None,
    };
    let who = match m["role"].as_str()? {
        "user" => "user",
        "assistant" => "assistant",
        _ => return None,
    };
    let said = match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => {
            let texts: Vec<&str> = parts
                .iter()
                .filter(|p| matches!(p["type"].as_str(), Some("text" | "input_text" | "output_text")))
                .filter_map(|p| p["text"].as_str())
                .collect();
            texts.join("\n\n")
        }
        _ => return None,
    };
    let said = said.trim();
    // Context the tool adds by itself, not something that was said.
    let added = ["<environment_context>", "<user_instructions>", "<system-reminder>", "<local-command-caveat>", "# AGENTS.md instructions"];
    (!said.is_empty() && !added.iter().any(|a| said.starts_with(a))).then(|| (who, said.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_join_back_exactly() {
        let long = format!("{}é\n\nshort\n\n{}", "word ".repeat(3000), "line of text\n".repeat(900));
        for t in ["", "one line", long.as_str()] {
            let p = pieces(t);
            assert_eq!(p.concat(), t);
            assert!(p.iter().all(|x| x.len() <= 4000));
        }
    }

    #[test]
    fn dates_come_from_names() {
        assert_eq!(named_day("2026-12-23_c3a85fdb.md").as_deref(), Some("2026-12-23"));
        assert_eq!(named_day("2026-12-28-013000-done.md").as_deref(), Some("2026-12-28 01:30"));
        assert_eq!(named_day("overview.md"), None);
    }
}
