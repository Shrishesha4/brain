use crate::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    env, fmt, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    Work,
    Personal,
    Global,
}

impl Area {
    pub const PROJECTS: [Area; 2] = [Area::Work, Area::Personal];

    pub fn as_str(self) -> &'static str {
        match self {
            Area::Work => "work",
            Area::Personal => "personal",
            Area::Global => "global",
        }
    }

    pub fn parse(s: &str) -> Option<Area> {
        match s.trim().to_ascii_lowercase().as_str() {
            "work" => Some(Area::Work),
            "personal" => Some(Area::Personal),
            "global" => Some(Area::Global),
            _ => None,
        }
    }
}

impl fmt::Display for Area {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The folders the person moved, kept in `folders.json`. One that is left out keeps its normal place.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Folders {
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    personal: Option<String>,
}

/// Every location the brain reads or writes.
#[derive(Clone, Debug)]
pub struct Home {
    pub root: PathBuf,
    /// Markdown notes: the source of truth.
    pub vault: PathBuf,
    /// Search index, settings and AI spending. A deleted index is rebuilt, except for sessions whose log is gone.
    pub data: PathBuf,
    pub work: PathBuf,
    pub personal: PathBuf,
    pub claude_logs: PathBuf,
    pub codex_logs: PathBuf,
}

impl Home {
    /// `BRAIN_HOME` replaces the home folder, which is how the tests stay away from real data.
    pub fn load() -> Result<Home> {
        let home = env::var_os("BRAIN_HOME").or_else(|| env::var_os("HOME")).unwrap_or_else(|| "/".into());
        let home = Home::at(Path::new(&home));
        let folders = home.folders()?;
        home.with(&folders)
    }

    fn folders_file(&self) -> PathBuf {
        self.data.join("folders.json")
    }

    /// A damaged file is an error. Carrying on with the normal folders would drop every project from the index.
    fn folders(&self) -> Result<Folders> {
        let file = self.folders_file();
        match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).with_context(|| format!("{} isn't valid", file.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Folders::default()),
            Err(e) => Err(e).with_context(|| format!("could not read {}", file.display())),
        }
    }

    fn with(mut self, f: &Folders) -> Result<Home> {
        let root = self.root.clone();
        for (place, moved) in [(&mut self.vault, &f.notes), (&mut self.work, &f.work), (&mut self.personal, &f.personal)] {
            let Some(moved) = moved else { continue };
            let path = moved.strip_prefix("~/").map_or_else(|| PathBuf::from(moved), |rest| root.join(rest));
            if !path.is_absolute() {
                bail!("{moved} isn't a full path");
            }
            *place = resolve(&path);
            if root.starts_with(&*place) {
                bail!("{moved} is too wide: choose a folder inside your home folder");
            }
        }
        let all = [("notes", &self.vault), ("work", &self.work), ("personal", &self.personal)];
        for (name, dir) in all {
            if let Some((other, _)) = all.iter().find(|(n, d)| *n != name && dir.starts_with(d)) {
                bail!("the {name} folder can't be inside the {other} folder");
            }
        }
        Ok(self)
    }

    /// Moves the notes, work or personal folder. Only the setting changes: nothing on disk is moved.
    pub fn set_folder(self, which: &str, path: &Path) -> Result<Home> {
        let mut f = self.folders()?;
        let path = Some(self.short(path));
        match which {
            "notes" => f.notes = path,
            "work" => f.work = path,
            "personal" => f.personal = path,
            _ => bail!("say notes, work or personal"),
        }
        let home = self.with(&f)?;
        fs::create_dir_all(&home.data)?;
        fs::write(home.folders_file(), serde_json::to_string_pretty(&f)?)?;
        Ok(home)
    }

    /// A path the way people write it, with `~` for the home folder.
    pub fn short(&self, path: &Path) -> String {
        path.strip_prefix(&self.root).map_or_else(|_| path.display().to_string(), |rest| format!("~/{}", rest.display()))
    }

    pub fn at(home: &Path) -> Home {
        // File events arrive with symlinks resolved, so compare against resolved paths.
        let home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
        let dev = home.join("dev");
        Home {
            root: home.clone(),
            vault: dev.join(".brain"),
            data: home.join("Library/Application Support/brain"),
            work: dev.join("work"),
            personal: dev.join("personal"),
            claude_logs: home.join(".claude/projects"),
            codex_logs: home.join(".codex/sessions"),
        }
    }

    pub fn dir(&self, area: Area) -> Option<&Path> {
        match area {
            Area::Work => Some(&self.work),
            Area::Personal => Some(&self.personal),
            Area::Global => None,
        }
    }

    /// Which area, and project if any, a folder belongs to.
    pub fn locate(&self, path: &Path) -> Option<(Area, Option<String>)> {
        let real = path.canonicalize();
        let path = real.as_deref().unwrap_or(path);
        Area::PROJECTS.into_iter().find_map(|area| {
            let rest = path.strip_prefix(self.dir(area)?).ok()?;
            let project = rest.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
            Some((area, project))
        })
    }
}

/// Follows symlinks, also for a folder that doesn't exist yet.
fn resolve(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => resolve(dir).join(name),
        _ => path.to_path_buf(),
    })
}
