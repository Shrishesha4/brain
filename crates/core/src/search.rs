use crate::{
    Area, Result,
    db::{self, Doc},
};
use rusqlite::{Connection, params_from_iter, types::Value};
use serde::Serialize;
use std::collections::HashMap;

/// Marks the start and end of a match in a snippet.
pub const MARK: [char; 2] = ['\u{2}', '\u{3}'];

#[derive(Debug, Serialize)]
pub struct Hit {
    #[serde(flatten)]
    pub doc: Doc,
    pub snippet: String,
    #[serde(skip)]
    pub text: String,
}

#[derive(Default)]
pub struct Filter<'a> {
    /// Areas that may be searched. Nothing outside this list is ever returned.
    pub areas: &'a [Area],
    pub project: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub limit: usize,
    /// Passages to return from one document.
    pub per_doc: usize,
}

/// Turns what was typed into a safe search: every word is quoted, so no character is an operator.
fn words(q: &str) -> Vec<String> {
    let mut out: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    let small = ["the", "a", "an", "is", "are", "was", "of", "to", "in", "on", "for", "and", "or", "how", "what", "do", "does", "i", "we", "it", "my", "did", "with"];
    if out.iter().any(|w| !small.contains(&w.as_str())) {
        out.retain(|w| !small.contains(&w.as_str()));
    }
    out.truncate(24);
    out
}

pub fn search(c: &Connection, query: &str, f: &Filter) -> Result<Vec<Hit>> {
    let words = words(query);
    if words.is_empty() || f.areas.is_empty() {
        return Ok(Vec::new());
    }
    let last = words.len() - 1;
    let terms: Vec<String> = words.iter().enumerate().map(|(i, w)| if i == last && w.len() > 2 { format!("\"{w}\"*") } else { format!("\"{w}\"") }).collect();
    let mut hits = run(c, &terms.join(" "), f)?;
    if hits.len() < 5 && words.len() > 1 {
        for h in run(c, &terms.join(" OR "), f)? {
            if !hits.iter().any(|x| x.doc.id == h.doc.id) {
                hits.push(h);
            }
        }
    }
    hits.truncate(f.limit.max(1));
    Ok(hits)
}

/// A word can be in most passages of a large memory, and scoring them all is what takes time. Matches are
/// read in order of importance (see `db::first_chunk`), so past this many only older sessions are left out.
const SCORED: usize = 60_000;

fn run(c: &Connection, expr: &str, f: &Filter) -> Result<Vec<Hit>> {
    let mut args: Vec<Value> = vec![expr.to_string().into()];
    let mut only = format!("d.area IN ({})", vec!["?"; f.areas.len()].join(","));
    args.extend(f.areas.iter().map(|a| Value::from(a.as_str().to_string())));
    for (col, v) in [("project", f.project), ("kind", f.kind)] {
        if let Some(v) = v {
            only.push_str(&format!(" AND d.{col}=?"));
            args.push(v.to_string().into());
        }
    }
    let sql = format!(
        "SELECT chunk, doc, words * CASE kind WHEN 'handoff' THEN 1.8 WHEN 'rules' THEN 1.6 WHEN 'note' THEN 1.6 WHEN 'memory' THEN 1.5 WHEN 'doc' THEN 1.2 WHEN 'session' THEN 1.0 ELSE 0.8 END AS score
         FROM (SELECT fts.rowid AS chunk, d.id AS doc, d.kind AS kind, bm25(fts, 4.0, 1.0) AS words
               FROM fts CROSS JOIN docs d ON d.id={} WHERE fts MATCH ? AND {only} ORDER BY fts.rowid DESC LIMIT {SCORED})
         ORDER BY score",
        db::DOC_OF
    );
    let mut ranked: Vec<(i64, i64)> = Vec::new();
    let mut q = c.prepare_cached(&sql)?;
    let mut rows = q.query(params_from_iter(args))?;
    while let Some(r) = rows.next()? {
        let (chunk, doc) = (r.get(0)?, r.get(1)?);
        if ranked.iter().filter(|x| x.1 == doc).count() < f.per_doc.max(1) {
            ranked.push((chunk, doc));
            if ranked.len() == f.limit.max(1) {
                break;
            }
        }
    }
    shown(c, expr, &ranked)
}

/// Reads the passages that will be shown. They are copied to a small table in memory for highlighting,
/// because asking the full index would repeat the whole search for every one of them.
fn shown(c: &Connection, expr: &str, ranked: &[(i64, i64)]) -> Result<Vec<Hit>> {
    c.execute_batch(&format!("CREATE VIRTUAL TABLE IF NOT EXISTS temp.shown USING fts5(title, text, tokenize='{}'); DELETE FROM temp.shown;", db::TOKENIZE))?;
    let mut copy = c.prepare_cached("INSERT INTO temp.shown(rowid,title,text) SELECT id,title,text FROM chunks WHERE id=?1")?;
    ranked.iter().try_for_each(|(chunk, _)| copy.execute([chunk]).map(|_| ()))?;
    let mut mark = c.prepare_cached("SELECT rowid, snippet(shown, 1, char(2), char(3), '…', 28) FROM temp.shown WHERE shown MATCH ?1")?;
    let mut snippets: HashMap<i64, String> = mark.query_map([expr], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut read = c.prepare_cached(&format!("SELECT {}, ch.text FROM docs d, chunks ch WHERE d.id=?1 AND ch.id=?2", db::DOC_COLS))?;
    ranked.iter().map(|(chunk, doc)| Ok(read.query_row([doc, chunk], |r| Ok(Hit { doc: db::doc(r)?, text: r.get(8)?, snippet: snippets.remove(chunk).unwrap_or_default() }))?)).collect()
}
