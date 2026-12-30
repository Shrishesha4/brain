//! Brings one project across from an `agent-memory` export. Everything is masked on the way in.
use crate::{Area, Context, Home, Result, bail, index, redact::redact, vault};
use std::{
    fs,
    path::{Path, PathBuf},
};

const TOOLS: [&str; 4] = ["claude", "codex", "antigravity", "opencode"];

#[derive(Default, Debug)]
pub struct Report {
    pub notes: usize,
    pub memories: usize,
    pub sessions: usize,
    pub masked: usize,
    /// Files where something was masked, by name only.
    pub masked_in: Vec<String>,
}

/// `mentions` keeps only files that name it at least ten times or are named after it, for history filed under another project.
pub fn run(home: &Home, src: &Path, export: &str, area: Area, project: &str, mentions: Option<&str>) -> Result<Report> {
    if area == Area::Global || project.is_empty() || project.contains(['/', '\\']) || project.starts_with('.') {
        bail!("import into work/<project> or personal/<project>");
    }
    if !src.join("by-project").is_dir() {
        bail!("{} doesn't look like an agent-memory export", src.display());
    }
    let to = home.vault.join(area.as_str()).join(project);
    let mut rep = Report::default();
    let wanted = |text: &str| mentions.is_none_or(|m| text.matches(m).count() >= 10);

    let overview = src.join("by-project").join(format!("{export}.md"));
    if mentions.is_none() && overview.is_file() {
        let note = format!(
            "# {project}: overview from the old Mac\n\n> Written by the agents on the Mac this was exported from. It can be wrong or out of date, so check it against the code. The project now lives in `{}`.\n\n",
            home.dir(area).map(|d| home.short(&d.join(project))).unwrap_or_default()
        );
        let body = fs::read_to_string(&overview)?;
        let body = body.split_once('\n').map_or("", |(_, rest)| rest).split("\n## Source history").next().unwrap_or_default().trim().to_string();
        put(home, &to.join("notes/overview-from-the-old-mac.md"), &format!("{note}{body}\n"), &mut rep)?;
        rep.notes += 1;
    }
    for tool in TOOLS {
        let from = src.join(tool).join("projects").join(export);
        for (dir, kind) in [("memory", "memory"), ("sessions", "sessions")] {
            for f in files(&from.join(dir)) {
                let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let text = String::from_utf8_lossy(&fs::read(&f)?).into_owned();
                // A file named after the project belongs to it, however often it is mentioned.
                let named = mentions.and_then(|m| m.rsplit('/').next()).is_some_and(|m| name.starts_with(m));
                if name == "MEMORY.md" || !(named || wanted(&text)) {
                    continue;
                }
                // The date stays first so sessions sort by day.
                let name = if kind == "sessions" { name.replacen('_', &format!("_{tool}-"), 1) } else { format!("{tool}-{name}") };
                put(home, &to.join(kind).join(name), &text, &mut rep)?;
                if kind == "memory" { rep.memories += 1 } else { rep.sessions += 1 }
            }
        }
    }
    Ok(rep)
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    index::walk(dir, &mut out);
    out.sort();
    out
}

fn put(home: &Home, to: &Path, text: &str, rep: &mut Report) -> Result<()> {
    let (text, n) = redact(text);
    if n > 0 {
        rep.masked += n;
        rep.masked_in.push(to.strip_prefix(&home.vault).unwrap_or(to).display().to_string());
    }
    vault::put(home, to, text.as_bytes()).with_context(|| format!("could not write {}", to.display()))
}
