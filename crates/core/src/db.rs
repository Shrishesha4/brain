use crate::{Area, Home, Result};
use rusqlite::{Connection, OptionalExtension, Row};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// Part of the file's name, so an older copy of this program that is still running keeps its own index
/// instead of replacing this one.
const VERSION: i64 = 2;

/// How text is split into words: accents and endings are ignored.
pub const TOKENIZE: &str = "porter unicode61 remove_diacritics 2";

/// A passage's id says which document it belongs to, so ranking a match needs no other table.
/// Highest first is the order of importance: written notes and docs, then sessions from new to old.
const TABLES: &str = "
CREATE TABLE docs(
  id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, area TEXT NOT NULL, project TEXT NOT NULL,
  kind TEXT NOT NULL, title TEXT NOT NULL, date TEXT NOT NULL,
  mtime INTEGER NOT NULL, size INTEGER NOT NULL, pos INTEGER NOT NULL DEFAULT 0);
CREATE INDEX docs_by_project ON docs(area, project, kind, date);
CREATE TABLE chunks(id INTEGER PRIMARY KEY, title TEXT NOT NULL, text TEXT NOT NULL);
CREATE VIRTUAL TABLE fts USING fts5(title, text, content='chunks', content_rowid='id', tokenize='TOKENIZE');
CREATE TABLE projects(area TEXT NOT NULL, name TEXT NOT NULL, head TEXT NOT NULL, info TEXT NOT NULL, PRIMARY KEY(area, name));
";

const TRIGGERS: &str = "
CREATE TRIGGER chunks_ai AFTER INSERT ON chunks BEGIN
  INSERT INTO fts(rowid, title, text) VALUES (new.id, new.title, new.text);
END;
CREATE TRIGGER chunks_ad AFTER DELETE ON chunks BEGIN
  INSERT INTO fts(fts, rowid, title, text) VALUES ('delete', old.id, old.title, old.text);
END;
";

/// The first version's index. Sessions whose log was deleted exist only there, so it is carried over, not rebuilt.
const CARRY_OVER: &str = "
INSERT INTO docs SELECT id,path,area,project,kind,title,date,mtime,size,pos FROM old.docs;
INSERT INTO projects SELECT area,name,head,info FROM old.projects;
INSERT INTO chunks SELECT ((d.kind<>'session')<<60)|(d.id<<20)|c.seq, c.title, c.text FROM old.docs d JOIN old.chunks c ON c.doc_id=d.id WHERE c.seq < 1<<20 ORDER BY 1;
INSERT INTO fts(fts) VALUES('rebuild');
";

/// Passages one document can have: about 2 GB of text.
pub const MAX_SEQ: i64 = 1 << 20;

/// The id of a document's first passage.
pub fn first_chunk(doc: i64, kind: &str) -> i64 {
    (i64::from(kind != "session") << 60) | (doc << 20)
}

/// Finds a passage's document. For use inside a query.
pub const DOC_OF: &str = "((fts.rowid >> 20) & 0xffffffffff)";

#[derive(Clone, Debug, Serialize)]
pub struct Doc {
    pub id: i64,
    pub path: String,
    pub area: Area,
    pub project: String,
    pub kind: String,
    pub title: String,
    pub date: String,
    pub size: i64,
}

pub const DOC_COLS: &str = "d.id, d.path, d.area, d.project, d.kind, d.title, d.date, d.size";

pub fn doc(r: &Row) -> rusqlite::Result<Doc> {
    Ok(Doc {
        id: r.get(0)?,
        path: r.get(1)?,
        area: Area::parse(&r.get::<_, String>(2)?).unwrap_or(Area::Global),
        project: r.get(3)?,
        kind: r.get(4)?,
        title: r.get(5)?,
        date: r.get(6)?,
        size: r.get(7)?,
    })
}

pub fn file(home: &Home) -> PathBuf {
    home.data.join(format!("index-v{VERSION}.db"))
}

pub fn open(home: &Home) -> Result<Connection> {
    fs::create_dir_all(&home.data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&home.data, fs::Permissions::from_mode(0o700))?;
    }
    let mut c = Connection::open(file(home))?;
    c.busy_timeout(Duration::from_secs(60))?;
    // Reading through mmap uses the system's own file cache, which macOS takes back when memory is short.
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-8192; PRAGMA mmap_size=4294967296; PRAGMA temp_store=MEMORY; PRAGMA journal_size_limit=4194304;")?;
    let ready = |c: &Connection| Ok::<_, rusqlite::Error>(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == VERSION);
    if !ready(&c)? {
        let old = first_version(home);
        if old.is_file() {
            c.execute("ATTACH ?1 AS old", [old.to_string_lossy()])?;
        }
        // Take the write lock first: the service and an agent may both be starting.
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !ready(&tx)? {
            tx.execute_batch(&TABLES.replace("TOKENIZE", TOKENIZE))?;
            if old.is_file() && tx.query_row("PRAGMA old.user_version", [], |r| r.get::<_, i64>(0))? == 1 {
                tx.execute_batch(CARRY_OVER)?;
            }
            tx.execute_batch(TRIGGERS)?;
            tx.pragma_update(None, "user_version", VERSION)?;
        }
        tx.commit()?;
        if old.is_file() {
            c.execute_batch("DETACH old")?;
        }
    }
    Ok(c)
}

fn first_version(home: &Home) -> PathBuf {
    home.data.join("index.db")
}

/// Removes the first version's index a week after its last use. Until then, agents that were already
/// running when Brain was updated can still read it.
pub fn drop_old(home: &Home) {
    let old = first_version(home);
    let idle = fs::metadata(&old).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(7 * 86_400));
    if idle && file(home).is_file() {
        for end in ["", "-wal", "-shm"] {
            _ = fs::remove_file(home.data.join(format!("index.db{end}")));
        }
    }
}

pub fn get(c: &Connection, id: i64) -> Result<Option<Doc>> {
    Ok(c.query_row(&format!("SELECT {DOC_COLS} FROM docs d WHERE d.id=?1"), [id], doc).optional()?)
}

pub fn by_path(c: &Connection, path: &Path) -> Result<Option<Doc>> {
    Ok(c.query_row(&format!("SELECT {DOC_COLS} FROM docs d WHERE d.path=?1"), [path.to_string_lossy()], doc).optional()?)
}

/// Which documents to list. `like` keeps only titles that contain it.
#[derive(Default)]
pub struct Pick<'a> {
    pub kind: &'a str,
    pub like: &'a str,
    pub skip: usize,
    pub limit: usize,
}

/// Newest first, a page at a time, so a project with thousands of sessions opens as fast as a new one.
pub fn list(c: &Connection, area: Area, project: &str, p: &Pick) -> Result<Vec<Doc>> {
    let mut q = c.prepare_cached(&format!(
        "SELECT {DOC_COLS} FROM docs d WHERE d.area=?1 AND d.project=?2 AND d.kind=?3 AND (?4='' OR instr(lower(d.title),lower(?4))>0) ORDER BY d.date DESC, d.id DESC LIMIT ?5 OFFSET ?6"
    ))?;
    let rows = q.query_map(rusqlite::params![area.as_str(), project, p.kind, p.like, p.limit as i64, p.skip as i64], doc)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// How many documents of each kind every project has.
pub fn counts(c: &Connection) -> Result<HashMap<(String, String), BTreeMap<String, i64>>> {
    let mut q = c.prepare_cached("SELECT area,project,kind,count(*) FROM docs GROUP BY area,project,kind")?;
    let mut rows = q.query([])?;
    let mut out: HashMap<_, BTreeMap<_, _>> = HashMap::new();
    while let Some(r) = rows.next()? {
        out.entry((r.get(0)?, r.get(1)?)).or_default().insert(r.get(2)?, r.get(3)?);
    }
    Ok(out)
}

/// The stored (already masked) text of a document.
pub fn text(c: &Connection, d: &Doc) -> Result<String> {
    Ok(part(c, d, 0, usize::MAX)?.0)
}

/// Text from byte `from`, up to `max` bytes, and the document's full length. Skipped passages are not
/// read from disk, so the end of a very long session is as quick to reach as its start.
pub fn part(c: &Connection, d: &Doc, from: usize, max: usize) -> Result<(String, usize)> {
    let first = first_chunk(d.id, &d.kind);
    let mut q = c.prepare_cached("SELECT id, octet_length(text) FROM chunks WHERE id BETWEEN ?1 AND ?2 ORDER BY id")?;
    let mut get = c.prepare_cached("SELECT text FROM chunks WHERE id=?1")?;
    let (mut out, mut at, mut full) = (String::new(), 0, false);
    let mut rows = q.query([first, first + MAX_SEQ - 1])?;
    while let Some(r) = rows.next()? {
        let (id, len) = (r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as usize);
        if !full && at + len > from {
            get.query_row([id], |r| {
                let t = r.get_ref(0)?.as_str()?;
                let start = t.ceil_char_boundary(from.saturating_sub(at));
                let end = t.floor_char_boundary(start.saturating_add(max - out.len())).max(start);
                out.push_str(&t[start..end]);
                full = end < t.len() || out.len() == max;
                Ok(())
            })?;
        }
        at += len;
    }
    Ok((out, at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{NewDoc, put};

    fn temp(name: &str) -> Home {
        let root = std::env::temp_dir().join(format!("brain-db-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Home::at(&root)
    }

    #[test]
    fn parts_join_back_exactly() {
        let h = temp("parts");
        let c = open(&h).unwrap();
        let text: String = (0..4000).map(|i| format!("línea {i} ✓ of the text\n{}", if i % 40 == 0 { "\n" } else { "" })).collect();
        for kind in ["note", "session"] {
            let id = put(&c, &NewDoc { path: kind, area: Area::Work, project: "p", kind, title: "t", date: "", mtime: 0, size: 0 }, &text).unwrap();
            let d = get(&c, id).unwrap().unwrap();
            assert!(super::text(&c, &d).unwrap() == text);
            for max in [7, 999, 2400, 50_000] {
                let mut all = String::new();
                while all.len() < text.len() {
                    let (p, total) = part(&c, &d, all.len(), max).unwrap();
                    assert!(!p.is_empty() && p.len() <= max && total == text.len());
                    all.push_str(&p);
                }
                assert!(all == text, "{kind} in steps of {max}");
            }
            assert_eq!(part(&c, &d, text.len() + 5, 100).unwrap(), (String::new(), text.len()));
        }
        fs::remove_dir_all(&h.root).unwrap();
    }

    #[test]
    fn the_first_version_is_carried_over() {
        let h = temp("carry");
        fs::create_dir_all(&h.data).unwrap();
        let old = Connection::open(first_version(&h)).unwrap();
        old.execute_batch(
            "CREATE TABLE docs(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, area TEXT NOT NULL, project TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, date TEXT NOT NULL, mtime INTEGER NOT NULL, size INTEGER NOT NULL, pos INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE chunks(id INTEGER PRIMARY KEY, doc_id INTEGER NOT NULL, seq INTEGER NOT NULL, title TEXT NOT NULL, text TEXT NOT NULL);
             CREATE TABLE projects(area TEXT NOT NULL, name TEXT NOT NULL, head TEXT NOT NULL, info TEXT NOT NULL, PRIMARY KEY(area, name));
             INSERT INTO docs VALUES(7,'/gone.jsonl','work','p','session','Old talk','2026-01-01',5,6,99),(9,'/n.md','work','p','note','Note','2026-01-02',1,2,0);
             INSERT INTO chunks VALUES(1,9,0,'Note','walrus note'),(2,7,1,'Old talk',' second'),(3,7,0,'Old talk','walrus first');
             PRAGMA user_version=1;",
        )
        .unwrap();
        let c = open(&h).unwrap();
        let d = get(&c, 7).unwrap().unwrap();
        assert_eq!((text(&c, &d).unwrap().as_str(), d.title.as_str()), ("walrus first second", "Old talk"));
        assert_eq!(c.query_row("SELECT pos FROM docs WHERE id=7", [], |r| r.get::<_, i64>(0)).unwrap(), 99, "a live log is continued, not read again");
        let hits = crate::search::search(&c, "walrus", &crate::search::Filter { areas: &[Area::Work], limit: 5, per_doc: 1, ..Default::default() }).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(first_version(&h).is_file(), "agents that are still running keep reading it");
        drop_old(&h);
        assert!(first_version(&h).is_file(), "not a week old yet");
        fs::remove_dir_all(&h.root).unwrap();
    }
}
