use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::history::history;
use crate::project::{PROJECT_FILE, StoreError, read_project_unvalidated};

#[derive(Debug)]
pub struct Workspace {
    pub root: PathBuf,
    pub projects: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub path: PathBuf,
    pub title: String,
    pub scene_count: usize,
    pub shot_count: usize,
    pub duration: u64,
    pub unresolved_stickies: usize,
    pub last_author: Option<String>,
    pub aspect: String,
    pub modified: String,
    pub thumbnail: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct CachedIndex {
    size: u64,
    modified: String,
    entry: IndexEntry,
}

pub fn open_workspace(root: &Path) -> Result<Workspace, StoreError> {
    let mut projects = Vec::new();
    for item in fs::read_dir(root)? {
        let item = item?;
        let path = item.path();
        if item.file_type()?.is_dir() && path.join(PROJECT_FILE).is_file() {
            projects.push(path);
        }
    }
    projects.sort();
    Ok(Workspace {
        root: root.to_path_buf(),
        projects,
    })
}

pub fn index(workspace: &Workspace) -> Result<Vec<IndexEntry>, StoreError> {
    workspace
        .projects
        .iter()
        .map(|path| index_project(&workspace.root, path))
        .collect()
}

fn index_project(root: &Path, dir: &Path) -> Result<IndexEntry, StoreError> {
    let document = dir.join(PROJECT_FILE);
    let metadata = document.metadata()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or_else(|| "0".into(), |duration| duration.as_millis().to_string());
    let path = dir
        .strip_prefix(root)
        .map_err(|_| StoreError::Io(std::io::Error::other("project is outside workspace")))?
        .to_path_buf();
    if let Some(mut entry) = read_cached(dir, metadata.len(), &modified)? {
        entry.path = path;
        return Ok(entry);
    }
    let (project, _) = read_project_unvalidated(dir)?;
    let shot_count = project.scenes.iter().map(|scene| scene.shots.len()).sum();
    let duration = project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .map(|shot| (shot.duration * f64::from(project.fps)).round() as u64)
        .sum();
    let last_author = history(dir, 1)?.first().map(|record| match &record.author {
        storyboard_core::Author::Human => "human".into(),
        storyboard_core::Author::Agent { agent, .. } => agent.name.clone(),
    });
    let thumbnail = first_non_empty_panel(&project).map(|_| PathBuf::from("thumbnail.png"));
    let entry = IndexEntry {
        path,
        title: project.title,
        scene_count: project.scenes.len(),
        shot_count,
        duration,
        unresolved_stickies: project
            .stickies
            .iter()
            .filter(|sticky| !sticky.resolved)
            .count(),
        last_author,
        aspect: format_aspect(project.format.width, project.format.height),
        modified: modified.clone(),
        thumbnail,
    };
    write_cached(dir, metadata.len(), &modified, &entry)?;
    Ok(entry)
}

fn read_cached(dir: &Path, size: u64, modified: &str) -> Result<Option<IndexEntry>, StoreError> {
    let path = dir.join(".cache/index.json");
    if !path.is_file() {
        return Ok(None);
    }
    let cached: CachedIndex = match serde_json::from_slice(&fs::read(&path)?) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    Ok((cached.size == size && cached.modified == modified).then_some(cached.entry))
}
fn write_cached(
    dir: &Path,
    size: u64,
    modified: &str,
    entry: &IndexEntry,
) -> Result<(), StoreError> {
    let cache = dir.join(".cache");
    fs::create_dir_all(&cache)?;
    let path = cache.join("index.json");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)?;
    serde_json::to_writer(
        &mut file,
        &CachedIndex {
            size,
            modified: modified.into(),
            entry: entry.clone(),
        },
    )
    .map_err(|error| StoreError::InvalidJson {
        path,
        message: error.to_string(),
    })?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}
fn format_aspect(width: u32, height: u32) -> String {
    let divisor = gcd(width, height);
    format!("{}:{}", width / divisor, height / divisor)
}
fn gcd(mut left: u32, mut right: u32) -> u32 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left.max(1)
}
fn first_non_empty_panel(project: &storyboard_core::Project) -> Option<()> {
    project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .flat_map(|shot| &shot.takes)
        .flat_map(|take| &take.panels)
        .find(|panel| {
            !panel.layers.is_empty()
                || !panel.strokes.is_empty()
                || !panel.title.is_empty()
                || !panel.direction.is_empty()
        })
        .map(|_| ())
}
