//! The desktop window. It reads the same files and index as the service and quits when closed.
use brain_core::{
    Area, Connection, Home, Result as Res,
    ai::{self, Ai, Answer, Settings, key},
    anyhow, bail,
    db::{self, Doc, Pick},
    index,
    project::{self, Info},
    search::{self, Filter, Hit},
    storage::{self, Apps, Cleanable, Done, Mac},
    vault,
};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path, process::Command};

type Out<T> = Result<T, String>;

fn with<T>(f: impl FnOnce(&Home, &mut Connection) -> Res<T>) -> Out<T> {
    let home = home()?;
    db::open(&home).and_then(|mut c| f(&home, &mut c)).map_err(|e| format!("{e:#}"))
}

fn home() -> Out<Home> {
    Home::load().map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    info: Info,
    counts: BTreeMap<String, i64>,
}

#[derive(Serialize)]
struct Overview {
    projects: Vec<Entry>,
    /// Notes shared across an area, and global notes.
    shared: Vec<Doc>,
    /// Where projects are looked for.
    folders: Vec<String>,
}

#[tauri::command(async)]
fn overview() -> Out<Overview> {
    with(|home, c| {
        let (mut projects, mut all) = (Vec::new(), db::counts(c)?);
        for area in Area::PROJECTS {
            for info in project::known(c, area)? {
                let counts = all.remove(&(area.to_string(), info.name.clone())).unwrap_or_default();
                projects.push(Entry { info, counts });
            }
        }
        let some = |kind| Pick { kind, limit: 200, ..Default::default() };
        let shared = [
            db::list(c, Area::Global, "", &some("rules"))?,
            db::list(c, Area::Global, "", &some("note"))?,
            db::list(c, Area::Personal, vault::SHARED, &some("note"))?,
            db::list(c, Area::Work, vault::SHARED, &some("note"))?,
        ]
        .concat();
        let folders = vec![home.short(&home.work), home.short(&home.personal)];
        Ok(Overview { projects, shared, folders })
    })
}

#[tauri::command(async)]
fn uncommitted(area: Area, name: String) -> Out<usize> {
    with(|_, c| {
        let p = project::known(c, area)?.into_iter().find(|p| p.name == name).ok_or_else(|| anyhow!("no such project"))?;
        Ok(project::uncommitted(Path::new(&p.path)))
    })
}

/// One page of a project's documents of one kind, newest first.
#[tauri::command(async)]
fn docs(area: Area, project: String, kind: String, like: String, skip: usize) -> Out<Vec<Doc>> {
    with(|_, c| db::list(c, area, &project, &Pick { kind: &kind, like: like.trim(), skip, limit: 200 }))
}

/// The few newest documents of each kind, for a project's first page.
#[tauri::command(async)]
fn recent(area: Area, project: String) -> Out<Vec<Doc>> {
    with(|_, c| {
        let kinds = [("handoff", 4), ("note", 6), ("session", 5), ("commit", 1), ("todo", 1)];
        let lists = kinds.map(|(kind, limit)| db::list(c, area, &project, &Pick { kind, limit, ..Default::default() }));
        Ok(lists.into_iter().collect::<Res<Vec<_>>>()?.concat())
    })
}

#[derive(Serialize)]
struct Page {
    doc: Doc,
    text: String,
    editable: bool,
    /// Where the next part of a long session starts.
    next: Option<usize>,
}

/// How much of a session is sent to the window at a time.
const PART: usize = 200_000;

#[tauri::command(async)]
fn read(id: i64, from: usize) -> Out<Page> {
    with(|home, c| {
        let doc = db::get(c, id)?.ok_or_else(|| anyhow!("that document is gone"))?;
        let path = Path::new(&doc.path);
        let editable = doc.kind != "session" && vault::describe(home, path).is_some();
        if editable {
            return Ok(Page { text: std::fs::read_to_string(path)?, doc, editable, next: None });
        }
        let (mut text, all) = db::part(c, &doc, from, if doc.kind == "session" { PART } else { usize::MAX })?;
        if from + text.len() < all
            && let Some(at) = ["\n## user\n", "\n## assistant\n"].iter().filter_map(|h| text.rfind(h)).max()
        {
            // End between two messages.
            text.truncate(at + 1);
        }
        let next = Some(from + text.len()).filter(|n| *n < all);
        Ok(Page { doc, text, editable, next })
    })
}

#[tauri::command(async)]
fn find(query: String, area: Option<Area>, project: Option<String>, kind: Option<String>) -> Out<Vec<Hit>> {
    with(|_, c| {
        let areas = area.map_or_else(|| vec![Area::Work, Area::Personal, Area::Global], |a| vec![a, Area::Global]);
        search::search(c, &query, &Filter { areas: &areas, project: project.as_deref(), kind: kind.as_deref(), limit: 40, per_doc: 1 })
    })
}

#[derive(Serialize)]
struct Saved {
    id: i64,
    masked: usize,
}

fn saved(home: &Home, c: &mut Connection, s: vault::Saved) -> Res<Saved> {
    index::note(c, home, &s.path)?;
    let doc = db::by_path(c, &s.path)?.ok_or_else(|| anyhow!("saved, but it could not be indexed"))?;
    Ok(Saved { id: doc.id, masked: s.masked })
}

#[tauri::command(async)]
fn create(area: Area, project: String, kind: String, title: String, body: String) -> Out<Saved> {
    with(|home, c| {
        if !matches!(kind.as_str(), "note" | "handoff") {
            bail!("only notes and handoffs can be created");
        }
        let s = vault::write(home, area, &project, &kind, &title, &body, false)?;
        saved(home, c, s)
    })
}

#[tauri::command(async)]
fn save(id: i64, text: String) -> Out<Saved> {
    with(|home, c| {
        let doc = db::get(c, id)?.ok_or_else(|| anyhow!("that document is gone"))?;
        let s = vault::save(home, Path::new(&doc.path), &text)?;
        saved(home, c, s)
    })
}

#[tauri::command(async)]
fn remove(id: i64) -> Out<()> {
    with(|home, c| {
        let doc = db::get(c, id)?.ok_or_else(|| anyhow!("that document is gone"))?;
        let path = Path::new(&doc.path);
        vault::remove(home, path)?;
        index::note(c, home, path)
    })
}

#[tauri::command(async)]
fn reveal(id: i64) -> Out<()> {
    with(|_, c| {
        let doc = db::get(c, id)?.ok_or_else(|| anyhow!("that document is gone"))?;
        if !doc.path.starts_with('/') {
            bail!("this isn't a file");
        }
        Command::new("/usr/bin/open").args(["-R", "--"]).arg(&doc.path).status()?;
        Ok(())
    })
}

#[tauri::command(async)]
fn open_folder(area: Area, name: String) -> Out<()> {
    with(|_, c| {
        let p = project::known(c, area)?.into_iter().find(|p| p.name == name).ok_or_else(|| anyhow!("no such project"))?;
        Command::new("/usr/bin/open").arg("--").arg(&p.path).status()?;
        Ok(())
    })
}

/// Links in notes open in the browser, and only web links.
#[tauri::command(async)]
fn open_link(url: String) -> Out<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only web links can be opened".into());
    }
    Command::new("/usr/bin/open").arg("--").arg(&url).status().map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct AiState {
    settings: Settings,
    has_key: bool,
    spent: f64,
}

#[tauri::command(async)]
fn ai_state() -> Out<AiState> {
    let home = home()?;
    Ok(AiState { settings: Settings::load(&home), has_key: key::get().is_some(), spent: ai::spent(&home) })
}

#[tauri::command(async)]
fn ai_settings(settings: Settings) -> Out<AiState> {
    settings.save(&home()?).map_err(|e| format!("{e:#}"))?;
    ai_state()
}

/// Takes the key and never gives it back: the window can only ask whether one is stored.
#[tauri::command(async)]
fn ai_key(value: Option<String>) -> Out<AiState> {
    value.map_or_else(key::clear, |v| key::set(&v)).map_err(|e| format!("{e:#}"))?;
    ai_state()
}

fn with_ai<T>(f: impl FnOnce(&Ai, &Connection) -> Res<T>) -> Out<T> {
    with(|home, c| {
        let key = key::get().ok_or_else(|| anyhow!("Add your OpenRouter key in Settings first."))?;
        f(&Ai { home, settings: &Settings::load(home), url: ai::OPENROUTER, key: &key }, c)
    })
}

#[tauri::command(async)]
fn ask(question: String, area: Option<Area>, project: Option<String>) -> Out<Answer> {
    with_ai(|ai, c| ai.ask(c, &question, area, project.as_deref()))
}

#[tauri::command(async)]
fn summarize(id: i64) -> Out<Answer> {
    with_ai(|ai, c| ai.summarize(c, id))
}

#[tauri::command(async)]
fn tags(area: Area, text: String) -> Out<Vec<String>> {
    with_ai(|ai, _| ai.tags(area, &text))
}

/// What was last measured. Quick, so the page can show it at once.
#[tauri::command(async)]
fn storage() -> Out<storage::Overview> {
    Ok(storage::overview(&home()?))
}

#[tauri::command(async)]
fn storage_measure() -> Out<storage::Overview> {
    storage::record(&Mac::new(&home()?)).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
fn storage_items() -> Out<Cleanable> {
    Ok(storage::cleanable(&Mac::new(&home()?)))
}

#[tauri::command(async)]
fn storage_clean(ids: Vec<String>) -> Out<Done> {
    Ok(storage::clean(&Mac::new(&home()?), &ids))
}

#[tauri::command(async)]
fn storage_apps() -> Out<Apps> {
    Ok(storage::apps(&Mac::new(&home()?)))
}

#[tauri::command(async)]
fn storage_uninstall(id: String, data: bool) -> Out<Done> {
    storage::uninstall(&Mac::new(&home()?), &id, data).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
fn storage_leftovers(ids: Vec<String>) -> Out<Done> {
    Ok(storage::remove_leftovers(&Mac::new(&home()?), &ids))
}

/// Opens one of two fixed places: the Trash, or the setting that lets Brain measure protected app data.
#[tauri::command(async)]
fn storage_open(place: String) -> Out<()> {
    let target = match place.as_str() {
        "trash" => home()?.root.join(".Trash").to_string_lossy().into_owned(),
        "access" => "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles".into(),
        _ => return Err("unknown place".into()),
    };
    Command::new("/usr/bin/open").arg("--").arg(target).status().map(|_| ()).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            overview, uncommitted, docs, recent, read, find, create, save, remove, reveal, open_folder, open_link, ai_state, ai_settings, ai_key, ask, summarize, tags, storage, storage_measure, storage_items, storage_clean,
            storage_apps, storage_uninstall, storage_leftovers, storage_open
        ])
        .run(tauri::generate_context!())
        .expect("could not start the window");
}
