use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Map;
use storyboard_core::{
    Author, Cut, Footprint, Format, Keyframe, Layout, Occurrence, Op, OpError, Position, Project,
    ReviewStatus, Scene, Source, Sticky, Take, TakeBody, TextFields, Timing, Viewport, apply,
    footprints, overlaps, validate,
};
use thiserror::Error;

use crate::history::{CommitRecord, read_records, records_since_from};
use crate::lock::ProjectLock;
use crate::version::version_of;

pub(crate) const PROJECT_FILE: &str = "project.json";

#[derive(Debug)]
pub struct Loaded {
    pub project: Project,
    pub version: String,
    pub dir: PathBuf,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("not a project: {0}")]
    NotAProject(PathBuf),
    #[error("invalid JSON in {path}: {message}")]
    InvalidJson { path: PathBuf, message: String },
    #[error("invalid project: {0:?}")]
    Invalid(Vec<storyboard_core::Issue>),
    #[error("project lock unavailable")]
    Locked,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug)]
pub enum CommitError {
    EmptyCommit,
    Conflict {
        current_version: String,
        intervening: Vec<CommitRecord>,
        overlapping: Vec<Footprint>,
    },
    Op(OpError),
    Store(StoreError),
    /// The project rename landed, but appending its durable commit record failed.
    LandedWithoutLog {
        record: CommitRecord,
        error: StoreError,
    },
}

impl From<StoreError> for CommitError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

pub fn open(dir: &Path) -> Result<Loaded, StoreError> {
    let (project, bytes) = read_project(dir)?;
    Ok(Loaded {
        project,
        version: version_of(&bytes),
        dir: dir.to_path_buf(),
    })
}

pub fn create(dir: &Path, title: &str, fps: u32, format: Format) -> Result<Loaded, StoreError> {
    let project = blank_project(title, fps, format);
    validate(&project).map_err(StoreError::Invalid)?;
    let bytes = serialize_project(&project)?;
    fs::create_dir_all(dir)?;
    let _lock = ProjectLock::acquire(dir).map_err(StoreError::from)?;
    let project_path = project_path(dir);
    match project_path.symlink_metadata() {
        Ok(_) => {
            return Err(StoreError::Io(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("project already exists: {}", project_path.display()),
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(StoreError::Io(error)),
    }
    ensure_project_directories(dir)?;
    let tmp = dir.join("project.json.tmp");
    remove_stale_tmp(&tmp)?;
    write_new_file_sync(&tmp, &bytes)?;
    fs::rename(&tmp, &project_path)?;
    sync_directory(dir)?;
    Ok(Loaded {
        project,
        version: version_of(&bytes),
        dir: dir.to_path_buf(),
    })
}

#[allow(clippy::result_large_err)]
pub fn commit(
    dir: &Path,
    base_version: &str,
    ops: Vec<Op>,
    author: Author,
) -> Result<CommitRecord, CommitError> {
    if ops.is_empty() {
        return Err(CommitError::EmptyCommit);
    }
    let project_path = project_path(dir);
    match project_path.symlink_metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(CommitError::Store(StoreError::NotAProject(project_path)));
        }
        Err(error) => return Err(CommitError::Store(StoreError::Io(error))),
    }
    let _lock = ProjectLock::acquire(dir).map_err(StoreError::from)?;
    let (mut project, old_bytes) = read_project(dir).map_err(CommitError::Store)?;
    let current_version = version_of(&old_bytes);
    let mut rebased = false;
    let mut intervening = Vec::new();

    if base_version != current_version {
        let records = read_records(dir).map_err(CommitError::Store)?;
        let Some(since) = records_since_from(&records, base_version) else {
            return Err(CommitError::Conflict {
                current_version,
                intervening,
                overlapping: Vec::new(),
            });
        };
        if !has_unbroken_chain(&since, base_version, &current_version) {
            return Err(CommitError::Conflict {
                current_version,
                intervening,
                overlapping: Vec::new(),
            });
        }
        let theirs: Vec<Footprint> = since
            .iter()
            .flat_map(|record| record.ops.iter())
            .flat_map(footprints)
            .collect();
        let ours: Vec<Footprint> = ops.iter().flat_map(footprints).collect();
        if overlaps(&ours, &theirs) {
            return Err(CommitError::Conflict {
                current_version,
                intervening: since,
                overlapping: overlapping_footprints(&ours, &theirs),
            });
        }
        intervening = since;
        rebased = true;
    }

    let mut inverses = Vec::with_capacity(ops.len());
    for op in &ops {
        match apply(&mut project, op) {
            Ok(inverse) => inverses.push(inverse),
            Err(_) if rebased => {
                return Err(CommitError::Conflict {
                    current_version,
                    intervening,
                    overlapping: Vec::new(),
                });
            }
            Err(error) => return Err(CommitError::Op(error)),
        }
    }
    inverses.reverse();
    let bytes = serialize_project(&project).map_err(CommitError::Store)?;
    let record = CommitRecord {
        version: version_of(&bytes),
        parent: current_version,
        at: unix_millis().to_string(),
        author,
        ops,
        inverses,
        rebased,
    };
    match persist_commit(dir, &old_bytes, &record, &bytes) {
        Ok(()) => {}
        Err(PersistError::BeforeLanding(error)) => return Err(CommitError::Store(error)),
        Err(PersistError::Landed(error)) => {
            return Err(CommitError::LandedWithoutLog { record, error });
        }
    }
    Ok(record)
}

fn has_unbroken_chain(records: &[CommitRecord], base_version: &str, current_version: &str) -> bool {
    records
        .first()
        .is_some_and(|record| record.parent == base_version)
        && records
            .windows(2)
            .all(|pair| pair[1].parent == pair[0].version)
        && records
            .last()
            .is_some_and(|record| record.version == current_version)
}

fn overlapping_footprints(ours: &[Footprint], theirs: &[Footprint]) -> Vec<Footprint> {
    let mut overlapping = Vec::new();
    for ours_footprint in ours {
        if overlaps(std::slice::from_ref(ours_footprint), theirs)
            && !overlapping.contains(ours_footprint)
        {
            overlapping.push(ours_footprint.clone());
        }
    }
    overlapping
}

enum PersistError {
    BeforeLanding(StoreError),
    Landed(StoreError),
}

fn persist_commit(
    dir: &Path,
    old_bytes: &[u8],
    record: &CommitRecord,
    new_bytes: &[u8],
) -> Result<(), PersistError> {
    ensure_project_directories(dir).map_err(PersistError::BeforeLanding)?;
    let history_dir = dir.join("history");
    let archive = history_dir.join(format!("{}-{}.json", unix_millis(), &record.parent[..8]));
    write_new_file_sync(&archive, old_bytes).map_err(PersistError::BeforeLanding)?;
    sync_directory(&history_dir).map_err(|error| {
        remove_created_file(&archive);
        PersistError::BeforeLanding(error)
    })?;

    let tmp = dir.join("project.json.tmp");
    if let Err(error) = remove_stale_tmp(&tmp) {
        remove_created_file(&archive);
        return Err(PersistError::BeforeLanding(error));
    }
    let log_path = history_dir.join("log.jsonl");
    let mut log = match prepare_log_for_append(&log_path, &history_dir) {
        Ok(file) => file,
        Err(error) => {
            remove_created_file(&archive);
            return Err(PersistError::BeforeLanding(error));
        }
    };
    let log_bytes = match serialize_record(&log_path, record) {
        Ok(bytes) => bytes,
        Err(error) => {
            remove_created_file(&archive);
            return Err(PersistError::BeforeLanding(error));
        }
    };
    let mut tmp_file = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
        Ok(file) => file,
        Err(error) => {
            remove_created_file(&archive);
            return Err(PersistError::BeforeLanding(StoreError::Io(error)));
        }
    };
    if let Err(error) = tmp_file
        .write_all(new_bytes)
        .and_then(|()| tmp_file.sync_all())
    {
        remove_created_file(&tmp);
        remove_created_file(&archive);
        return Err(PersistError::BeforeLanding(StoreError::Io(error)));
    }
    drop(tmp_file);
    if let Err(error) = fs::rename(&tmp, project_path(dir)) {
        remove_created_file(&tmp);
        remove_created_file(&archive);
        return Err(PersistError::BeforeLanding(StoreError::Io(error)));
    }
    if let Err(error) = sync_directory(dir) {
        return Err(PersistError::Landed(error));
    }
    if let Err(error) = append_record(&mut log, &log_bytes) {
        return Err(PersistError::Landed(error));
    }
    Ok(())
}

fn serialize_record(path: &Path, record: &CommitRecord) -> Result<Vec<u8>, StoreError> {
    let mut bytes = serde_json::to_vec(record).map_err(|error| StoreError::InvalidJson {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn append_record(file: &mut File, bytes: &[u8]) -> Result<(), StoreError> {
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(crate) fn read_project_unvalidated(dir: &Path) -> Result<(Project, Vec<u8>), StoreError> {
    let path = project_path(dir);
    match path.symlink_metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(StoreError::NotAProject(path));
        }
        Err(error) => return Err(StoreError::Io(error)),
    }
    reject_symlink(&path)?;
    let bytes = fs::read(&path)?;
    let project = serde_json::from_slice(&bytes).map_err(|error| StoreError::InvalidJson {
        path,
        message: error.to_string(),
    })?;
    Ok((project, bytes))
}

fn read_project(dir: &Path) -> Result<(Project, Vec<u8>), StoreError> {
    let (project, bytes) = read_project_unvalidated(dir)?;
    validate(&project).map_err(StoreError::Invalid)?;
    Ok((project, bytes))
}

fn serialize_project(project: &Project) -> Result<Vec<u8>, StoreError> {
    let mut bytes =
        serde_json::to_vec_pretty(project).map_err(|error| StoreError::InvalidJson {
            path: PathBuf::from(PROJECT_FILE),
            message: error.to_string(),
        })?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn ensure_project_directories(dir: &Path) -> Result<(), StoreError> {
    let mut created = false;
    for name in ["assets", "history", ".cache"] {
        let path = dir.join(name);
        match path.symlink_metadata() {
            Ok(_) => ensure_real_directory(&path)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&path)?;
                created = true;
            }
            Err(error) => return Err(StoreError::Io(error)),
        }
    }
    if created {
        sync_directory(dir)?;
    }
    Ok(())
}

pub(crate) fn ensure_real_directory(path: &Path) -> Result<(), StoreError> {
    let metadata = path.symlink_metadata()?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected real directory: {}", path.display()),
        )));
    }
    Ok(())
}

pub(crate) fn reject_symlink(path: &Path) -> Result<(), StoreError> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(StoreError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("refusing symlink: {}", path.display()),
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(StoreError::Io(error)),
    }
    Ok(())
}

fn write_new_file_sync(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    match file.write_all(bytes).and_then(|()| file.sync_all()) {
        Ok(()) => Ok(()),
        Err(error) => {
            drop(file);
            remove_created_file(path);
            Err(StoreError::Io(error))
        }
    }
}

fn remove_stale_tmp(path: &Path) -> Result<(), StoreError> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing symlink: {}", path.display()),
        ))),
        Ok(metadata) if metadata.is_file() => {
            fs::remove_file(path)?;
            Ok(())
        }
        Ok(_) => Err(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected regular file: {}", path.display()),
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(StoreError::Io(error)),
    }
}

fn remove_created_file(path: &Path) {
    if matches!(path.symlink_metadata(), Ok(metadata) if metadata.is_file()) {
        let _ = fs::remove_file(path);
    }
}

fn prepare_log_for_append(path: &Path, history_dir: &Path) -> Result<File, StoreError> {
    reject_symlink(path)?;
    match path.symlink_metadata() {
        Ok(_) => {
            repair_log_tail(path)?;
            Ok(OpenOptions::new().append(true).open(path)?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let file = OpenOptions::new()
                .append(true)
                .create_new(true)
                .open(path)?;
            file.sync_all()?;
            sync_directory(history_dir)?;
            Ok(file)
        }
        Err(error) => Err(StoreError::Io(error)),
    }
}

fn repair_log_tail(path: &Path) -> Result<(), StoreError> {
    const CHUNK_SIZE: u64 = 8 * 1024;

    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(());
    }
    let mut end = length;
    let tail_start = loop {
        let start = end.saturating_sub(CHUNK_SIZE);
        let mut chunk = vec![0; (end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut chunk)?;
        if let Some(index) = chunk.iter().rposition(|byte| *byte == b'\n') {
            break start + index as u64 + 1;
        }
        if start == 0 {
            break 0;
        }
        end = start;
    };
    if tail_start == length {
        return Ok(());
    }
    let mut tail = Vec::with_capacity((length - tail_start) as usize);
    file.seek(SeekFrom::Start(tail_start))?;
    file.read_to_end(&mut tail)?;
    if serde_json::from_slice::<CommitRecord>(&tail).is_ok() {
        file.seek(SeekFrom::End(0))?;
        file.write_all(b"\n")?;
    } else {
        file.set_len(tail_start)?;
    }
    file.sync_all()?;
    Ok(())
}

fn sync_directory(dir: &Path) -> Result<(), StoreError> {
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn project_path(dir: &Path) -> PathBuf {
    dir.join(PROJECT_FILE)
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn blank_project(title: &str, fps: u32, format: Format) -> Project {
    let scene_id = "scene-1".to_owned();
    let take_id = "take-1".to_owned();
    let cut_id = "cut-1".to_owned();
    Project {
        schema: storyboard_core::SCHEMA.into(),
        title: title.into(),
        fps,
        format,
        scenes: vec![Scene {
            id: scene_id.clone(),
            title: "Scene 1".into(),
            takes: vec![Take {
                id: take_id.clone(),
                name: "Take 1".into(),
                body: TakeBody {
                    duration: 1.0,
                    text: TextFields::default(),
                    keyframes: vec![Keyframe {
                        id: "keyframe-1".into(),
                        time: 0.0,
                        title: "Frame 1".into(),
                        direction: String::new(),
                        background: "#000000".into(),
                        layers: Vec::new(),
                        strokes: Vec::new(),
                        review_status: ReviewStatus::Unreviewed,
                        extra: Map::new(),
                    }],
                    extra: Map::new(),
                },
            }],
            extra: Map::new(),
        }],
        cuts: vec![Cut {
            id: cut_id.clone(),
            name: "Main".into(),
            items: vec![Occurrence {
                id: "occurrence-1".into(),
                source: Source::Scene { scene_id, take_id },
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: u64::from(fps),
            }],
        }],
        root_cut: cut_id,
        stickies: Vec::<Sticky>::new(),
        layout: Layout {
            positions: BTreeMap::<String, Position>::new(),
            viewport: Viewport {
                x: 0.0,
                y: 0.0,
                zoom: 1.0,
            },
        },
        extra: Map::new(),
    }
}
