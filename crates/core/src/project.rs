//! What a project is: its languages, git state, documents, commits and to-dos.
use crate::{Area, Home, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub area: Area,
    pub name: String,
    pub path: String,
    pub stack: Vec<String>,
    pub branch: String,
    pub head: String,
    pub last_commit: String,
    pub last_commit_date: String,
}

pub(crate) fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("/usr/bin/git")
        // A cloned repo can name a program for git to run here; it must not run just by being listed.
        .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", "-C"])
        .arg(root)
        .args(args)
        // Never touch the repo, not even to refresh git's own cache.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Folders and generated files that never hold documentation worth indexing.
pub fn ignored(part: &str) -> bool {
    matches!(
        part,
        "node_modules" | "target" | "dist" | "build" | "vendor" | "venv" | ".venv" | "__pycache__" | ".next" | ".svelte-kit" | ".wrangler" | ".data" | ".dart_tool" | "Pods" | "DerivedData" | "coverage" | ".turbo" | ".cache"
    )
}

pub fn folders(home: &Home, area: Area) -> Vec<String> {
    let Some(dir) = home.dir(area) else { return Vec::new() };
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

pub fn known(c: &Connection, area: Area) -> Result<Vec<Info>> {
    let mut q = c.prepare("SELECT info FROM projects WHERE area=?1 ORDER BY name COLLATE NOCASE")?;
    let rows = q.query_map([area.as_str()], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.iter().filter_map(|s| serde_json::from_str(s).ok()).collect())
}

/// Markdown files git tracks or would track, so ignored folders are left out.
pub fn docs(root: &Path) -> Vec<String> {
    let listed = git(root, &["ls-files", "-co", "--exclude-standard", "-z", "--", "*.md"]).unwrap_or_default();
    let mut out: Vec<String> = listed.split('\0').filter(|p| !p.is_empty() && !p.split('/').any(ignored)).map(str::to_string).collect();
    out.sort();
    out.dedup();
    out.truncate(3000);
    out
}

pub fn scan(area: Area, name: &str, root: &Path) -> Info {
    let last = git(root, &["log", "-1", "--format=%H%x1f%s%x1f%cd", "--date=format:%Y-%m-%d %H:%M"]).unwrap_or_default();
    let mut last = last.trim_end().split('\u{1f}').map(str::to_string);
    Info {
        area,
        name: name.into(),
        path: root.to_string_lossy().into_owned(),
        stack: stack(root),
        branch: git(root, &["branch", "--show-current"]).unwrap_or_default().trim().into(),
        head: last.next().unwrap_or_default(),
        last_commit: crate::redact::redact(&last.next().unwrap_or_default()).0.into_owned(),
        last_commit_date: last.next().unwrap_or_default(),
    }
}

/// Files changed but not committed. Asked for only when someone looks, never on a timer.
pub fn uncommitted(root: &Path) -> usize {
    git(root, &["status", "--porcelain"]).map_or(0, |s| s.lines().count())
}

pub fn commits(root: &Path) -> String {
    git(root, &["log", "-300", "--format=- %cd %h %s", "--date=short"]).unwrap_or_default()
}

pub fn todos(root: &Path) -> String {
    let found = git(root, &["grep", "-nIE", "--max-count=5", r"\b(TODO|FIXME|HACK)\b[:( ]", "--", ".", ":!*.md", ":!*.lock", ":!*lock.json", ":!*.min.*", ":!*.svg"]).unwrap_or_default();
    found.lines().take(300).map(|l| format!("- {}\n", l.chars().take(220).collect::<String>())).collect()
}

fn stack(root: &Path) -> Vec<String> {
    let listed = git(root, &["ls-files", "-co", "--exclude-standard", "-z"]).unwrap_or_default();
    let mut out = BTreeSet::new();
    let shallow = listed.split('\0').filter(|p| p.matches('/').count() <= 2 && !p.split('/').any(ignored));
    for p in shallow {
        let name = p.rsplit('/').next().unwrap_or(p);
        match name {
            "Cargo.toml" => _ = out.insert("Rust"),
            "go.mod" => _ = out.insert("Go"),
            "requirements.txt" | "pyproject.toml" => _ = out.insert("Python"),
            "pubspec.yaml" => _ = out.insert("Flutter"),
            "Package.swift" => _ = out.insert("Swift"),
            "Dockerfile" => _ = out.insert("Docker"),
            "package.json" => {
                let text = fs::read_to_string(root.join(p)).unwrap_or_default();
                let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                let has = |d: &str| !v["dependencies"][d].is_null() || !v["devDependencies"][d].is_null();
                let known = [("next", "Next.js"), ("svelte", "Svelte"), ("react-native", "React Native"), ("react", "React"), ("vue", "Vue"), ("wrangler", "Cloudflare")];
                let before = out.len();
                out.extend(known.iter().filter(|(d, _)| has(d)).map(|(_, n)| *n));
                if out.len() == before {
                    out.insert("Node");
                }
            }
            n if n.starts_with("docker-compose") || n.starts_with("compose.") => _ = out.insert("Docker"),
            _ => {}
        }
    }
    if out.contains("Next.js") {
        out.remove("React");
    }
    if out.len() > 1 {
        out.remove("Node");
    }
    out.into_iter().map(String::from).collect()
}
