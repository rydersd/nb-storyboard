use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
#[cfg(feature = "render")]
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
#[cfg(feature = "render")]
use storyboard_core::sample;
use storyboard_core::{CompileError, compile_cut};

use crate::project::{PROJECT_FILE, ensure_real_directory, read_project_unvalidated};
use crate::{Loaded, StoreError, open, version_of};

const CACHE_DIR: &str = ".cache";
const CACHE_FILE: &str = "index.json";
const CACHE_SCHEMA: u32 = 4;
const MAX_INDEX_TEXT_BYTES: usize = 200;

#[derive(Debug)]
pub struct Workspace {
    pub root: PathBuf,
    pub projects: Vec<PathBuf>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct IndexEntry {
    pub dir: PathBuf,
    pub title: String,
    pub version: String,
    pub scenes: usize,
    pub root_cut_frames: u64,
    pub fps: u32,
    pub modified: String,
    pub thumbnail: Option<PathBuf>,
    pub broken: Option<String>,
}

#[derive(Deserialize)]
struct WorkspaceFile {
    projects: Vec<PathBuf>,
}

#[derive(Deserialize, Serialize)]
struct CachedIndex {
    schema: u32,
    size: u64,
    modified: Modified,
    version: String,
    title_from_project: bool,
    entry: IndexEntry,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
struct Modified {
    seconds: u64,
    nanos: u32,
}

impl Modified {
    fn from_system_time(time: SystemTime) -> Option<Self> {
        time.duration_since(UNIX_EPOCH).ok().map(|duration| Self {
            seconds: duration.as_secs(),
            nanos: duration.subsec_nanos(),
        })
    }

    fn display(self) -> String {
        format!("{}.{:09}", self.seconds, self.nanos)
    }
}

pub fn open_workspace(path: &Path) -> Result<Workspace, StoreError> {
    if path.is_dir() {
        let mut projects = Vec::new();
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let candidate = entry.path();
            if candidate.is_dir() && candidate.join(PROJECT_FILE).is_file() {
                projects.push(candidate);
            }
        }
        projects.sort();
        return Ok(Workspace {
            root: path.to_path_buf(),
            projects,
        });
    }

    let bytes = fs::read(path)?;
    let file: WorkspaceFile =
        serde_json::from_slice(&bytes).map_err(|error| StoreError::InvalidJson {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    let root = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
    let projects = file
        .projects
        .into_iter()
        .map(|project| {
            if project.is_absolute() {
                project
            } else {
                root.join(project)
            }
        })
        .collect();
    Ok(Workspace { root, projects })
}

pub fn index(workspace: &Workspace) -> Vec<IndexEntry> {
    workspace
        .projects
        .iter()
        .map(|dir| index_project(dir))
        .collect()
}

fn index_project(dir: &Path) -> IndexEntry {
    let project_path = dir.join(PROJECT_FILE);
    let metadata = project_path
        .symlink_metadata()
        .ok()
        .filter(|metadata| !metadata.file_type().is_symlink());
    let size = metadata.as_ref().map_or(0, fs::Metadata::len);
    let modified = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(Modified::from_system_time)
        .unwrap_or(Modified {
            seconds: 0,
            nanos: 0,
        });

    if metadata.is_some()
        && let Some(entry) = read_cached_entry(dir, size, modified)
    {
        return entry;
    }

    let (entry, cacheable, title_from_project) = match open_for_index(dir) {
        Ok(loaded) => {
            let (root_cut_frames, broken) =
                match compile_cut(&loaded.project, &loaded.project.root_cut) {
                    Ok(compiled) => (compiled.total_frames, None),
                    Err(error) => (
                        0,
                        Some(truncate_index_text(format!(
                            "{}",
                            DisplayCompileError(&error)
                        ))),
                    ),
                };
            let thumbnail = thumbnail_for_index(dir, &loaded);
            (
                IndexEntry {
                    dir: dir.to_path_buf(),
                    title: truncate_index_text(loaded.project.title),
                    version: loaded.version,
                    scenes: loaded.project.scenes.len(),
                    root_cut_frames,
                    fps: loaded.project.fps,
                    modified: modified.display(),
                    thumbnail,
                    broken,
                },
                true,
                true,
            )
        }
        Err(error) => {
            let cacheable = matches!(
                &error,
                StoreError::InvalidJson { .. } | StoreError::Invalid(_)
            );
            (
                broken_entry(dir, &project_path, modified, broken_reason(&error)),
                cacheable,
                false,
            )
        }
    };
    if cacheable {
        let mut cached_entry = entry.clone();
        cached_entry.thumbnail = entry
            .thumbnail
            .as_deref()
            .and_then(Path::file_name)
            .map(PathBuf::from);
        write_cached_entry(
            dir,
            &CachedIndex {
                schema: CACHE_SCHEMA,
                size,
                modified,
                version: entry.version.clone(),
                title_from_project,
                entry: cached_entry,
            },
        );
    }
    entry
}

fn open_for_index(dir: &Path) -> Result<Loaded, StoreError> {
    match open(dir) {
        Ok(loaded) => Ok(loaded),
        Err(StoreError::Invalid(issues)) if issues.iter().all(is_render_validation_issue) => {
            let (project, bytes) = read_project_unvalidated(dir)?;
            Ok(Loaded {
                project,
                version: version_of(&bytes),
                dir: dir.to_path_buf(),
            })
        }
        Err(error) => Err(error),
    }
}

fn is_render_validation_issue(issue: &storyboard_core::Issue) -> bool {
    matches!(
        issue.message.as_str(),
        "keyframe background must be a supported color"
            | "sticky color must be a supported color"
            | "layer geometry must be within 1000000"
            | "text font_size must be no more than 4096"
            | "text color must be a supported color"
            | "solid fill must be a supported color"
            | "layer color must be a supported color"
    )
}

fn broken_entry(dir: &Path, project_path: &Path, modified: Modified, broken: String) -> IndexEntry {
    let version = project_path
        .symlink_metadata()
        .ok()
        .filter(|metadata| !metadata.file_type().is_symlink())
        .and_then(|_| fs::read(project_path).ok())
        .map(|bytes| version_of(&bytes))
        .unwrap_or_default();
    IndexEntry {
        dir: dir.to_path_buf(),
        title: title_from_dir(dir),
        version,
        scenes: 0,
        root_cut_frames: 0,
        fps: 0,
        modified: modified.display(),
        thumbnail: None,
        broken: Some(truncate_index_text(broken)),
    }
}

fn read_cached_entry(dir: &Path, size: u64, modified: Modified) -> Option<IndexEntry> {
    let cache_dir = dir.join(CACHE_DIR);
    ensure_real_directory(&cache_dir).ok()?;
    let cache_path = cache_dir.join(CACHE_FILE);
    let metadata = cache_path.symlink_metadata().ok()?;
    if metadata.file_type().is_symlink() {
        return None;
    }
    let bytes = fs::read(cache_path).ok()?;
    let cached: CachedIndex = serde_json::from_slice(&bytes).ok()?;
    if cached.schema != CACHE_SCHEMA
        || cached.size != size
        || cached.modified != modified
        || cached.version != cached.entry.version
    {
        return None;
    }
    let mut entry = cached.entry;
    entry.dir = dir.to_path_buf();
    entry.thumbnail = entry.thumbnail.and_then(|path| {
        (path.components().count() == 1 && path.file_name().is_some())
            .then(|| dir.join(CACHE_DIR).join(path))
    });
    if entry.thumbnail.as_ref().is_some_and(|path| !path.is_file()) {
        entry.thumbnail = None;
    }
    if !cached.title_from_project {
        entry.title = title_from_dir(dir);
    }
    Some(entry)
}

#[cfg(feature = "render")]
fn thumbnail_for_index(dir: &Path, loaded: &crate::Loaded) -> Option<PathBuf> {
    thumbnail(dir, loaded).ok()
}

#[cfg(not(feature = "render"))]
fn thumbnail_for_index(_dir: &Path, _loaded: &crate::Loaded) -> Option<PathBuf> {
    None
}

#[cfg(feature = "render")]
pub fn thumbnail(dir: &Path, loaded: &crate::Loaded) -> Result<PathBuf, StoreError> {
    let sample = sample(&loaded.project, 0)
        .map_err(|error| StoreError::Io(io::Error::other(format!("{error:?}"))))?
        .ok_or_else(|| StoreError::Io(io::Error::other("root cut has no frames")))?;
    let scene = loaded
        .project
        .scenes
        .iter()
        .find(|scene| scene.id == sample.scene_id)
        .ok_or_else(|| StoreError::Io(io::Error::other("root cut scene missing")))?;
    let take = scene
        .takes
        .iter()
        .find(|take| take.id == sample.take_id)
        .ok_or_else(|| StoreError::Io(io::Error::other("root cut take missing")))?;
    let keyframe = take
        .body
        .keyframes
        .iter()
        .rev()
        .find(|keyframe| keyframe.time <= sample.local_time)
        .or_else(|| take.body.keyframes.first())
        .ok_or_else(|| StoreError::Io(io::Error::other("take has no keyframes")))?;
    let cache = ensure_cache_directory(dir)?;
    let path = cache.join(format!("thumb-{}.png", &loaded.version[..8]));
    if path.is_file() {
        return Ok(path);
    }
    let bytes = catch_unwind(AssertUnwindSafe(|| {
        storyboard_core::render_frame(
            &loaded.project,
            dir,
            &scene.id,
            &take.id,
            &keyframe.id,
            &storyboard_core::RenderOptions { width: 320 },
        )
    }))
    .map_err(|_| StoreError::Io(io::Error::other("thumbnail renderer panicked")))?
    .map_err(|error| StoreError::Io(io::Error::other(error.to_string())))?;
    let tmp = cache.join(format!("thumb.{}.tmp", temporary_suffix()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = file.write_all(&bytes);
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }
    Ok(path)
}

pub fn ensure_cache_directory(dir: &Path) -> Result<PathBuf, StoreError> {
    let cache = dir.join(CACHE_DIR);
    match cache.symlink_metadata() {
        Ok(_) => ensure_real_directory(&cache)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&cache)?,
        Err(error) => return Err(error.into()),
    }
    Ok(cache)
}

pub fn ensure_snapshots_directory(dir: &Path) -> Result<PathBuf, StoreError> {
    let snapshots = ensure_cache_directory(dir)?.join("snapshots");
    match snapshots.symlink_metadata() {
        Ok(_) => ensure_real_directory(&snapshots)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&snapshots)?,
        Err(error) => return Err(error.into()),
    }
    Ok(snapshots)
}

fn write_cached_entry(dir: &Path, cached: &CachedIndex) {
    let _ = write_cached_entry_inner(dir, cached);
}

fn write_cached_entry_inner(dir: &Path, cached: &CachedIndex) -> Result<(), io::Error> {
    let cache_dir = dir.join(CACHE_DIR);
    match cache_dir.symlink_metadata() {
        Ok(_) => ensure_real_directory(&cache_dir).map_err(store_error_to_io)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&cache_dir)?,
        Err(error) => return Err(error),
    }

    let path = cache_dir.join(CACHE_FILE);
    let tmp = cache_dir.join(format!("{CACHE_FILE}.{}.tmp", temporary_suffix()));
    let bytes = serde_json::to_vec(cached).map_err(io::Error::other)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let write_result = file.write_all(&bytes);
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

fn title_from_dir(dir: &Path) -> String {
    truncate_index_text(
        dir.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

fn truncate_index_text(value: String) -> String {
    if value.len() <= MAX_INDEX_TEXT_BYTES {
        return value;
    }

    let mut end = MAX_INDEX_TEXT_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

fn broken_reason(error: &StoreError) -> String {
    match error {
        StoreError::InvalidJson { message, .. } => message.clone(),
        StoreError::Invalid(issues) => format!("{issues:?}"),
        _ => error.to_string(),
    }
}

struct DisplayCompileError<'a>(&'a CompileError);

impl fmt::Display for DisplayCompileError<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            CompileError::TrimExceedsSource(id) => write!(formatter, "trim exceeds source: {id}"),
            CompileError::Cycle => formatter.write_str("cycle in cut graph"),
            CompileError::TooManySegments => formatter.write_str("too many compiled segments"),
            CompileError::TooLong => formatter.write_str("cut exceeds maximum length"),
            CompileError::MissingCut(id) => write!(formatter, "missing cut: {id}"),
            CompileError::MissingTake(id) => write!(formatter, "missing take: {id}"),
        }
    }
}

fn temporary_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn store_error_to_io(error: StoreError) -> io::Error {
    match error {
        StoreError::Io(error) => error,
        other => io::Error::other(other.to_string()),
    }
}
