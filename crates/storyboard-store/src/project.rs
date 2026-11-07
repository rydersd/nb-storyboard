use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use storyboard_core::{
    Author, Format, Layout, Op, OpError, Project, ValidationIssue, apply, footprint::disjoint,
    validate,
};
use thiserror::Error;

use crate::history::{
    CommitRecord, CommitSummary, append_record, read_records, records_since_from,
    repair_log_tail_for_dir,
};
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
    Invalid(Vec<ValidationIssue>),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug)]
pub enum CommitError {
    EmptyCommit,
    Conflict {
        current_version: String,
        reason: String,
        intervening: Vec<CommitSummary>,
    },
    Op(OpError),
    Store(StoreError),
    LandedWithoutLog {
        record: Box<CommitRecord>,
        error: StoreError,
    },
}
impl From<StoreError> for CommitError {
    fn from(value: StoreError) -> Self {
        Self::Store(value)
    }
}

pub fn open(dir: &Path) -> Result<Loaded, StoreError> {
    repair_log_tail_for_dir(dir)?;
    let (project, bytes) = read_project(dir)?;
    Ok(Loaded {
        project,
        version: version_of(&bytes),
        dir: dir.to_path_buf(),
    })
}

pub fn create(dir: &Path, title: &str, fps: u32, format: Format) -> Result<Loaded, StoreError> {
    fs::create_dir_all(dir)?;
    let _lock = ProjectLock::acquire(dir)?;
    let path = project_path(dir);
    if path.exists() {
        return Err(StoreError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "project already exists",
        )));
    }
    ensure_project_directories(dir)?;
    write_gitignore(dir)?;
    let project = Project {
        schema: "nb-storyboard/v1".into(),
        title: title.into(),
        fps,
        format,
        scenes: Vec::new(),
        cuts: Vec::new(),
        active_cut: None,
        stickies: Vec::new(),
        layout: Layout {
            positions: BTreeMap::new(),
            extra: Map::new(),
        },
        extra: Map::new(),
    };
    let issues = validate(&project);
    if !issues.is_empty() {
        return Err(StoreError::Invalid(issues));
    }
    let bytes = serialize_project(&project)?;
    write_atomic(dir, &bytes)?;
    Ok(Loaded {
        project,
        version: version_of(&bytes),
        dir: dir.to_path_buf(),
    })
}

pub fn commit(
    dir: &Path,
    base_version: &str,
    ops: Vec<Op>,
    author: Author,
    note: Option<String>,
) -> Result<CommitRecord, CommitError> {
    if ops.is_empty() {
        return Err(CommitError::EmptyCommit);
    }
    let _lock = ProjectLock::acquire(dir).map_err(StoreError::from)?;
    repair_log_tail_for_dir(dir).map_err(CommitError::Store)?;
    let (project, old_bytes) = read_project(dir).map_err(CommitError::Store)?;
    let current_version = version_of(&old_bytes);
    let records =
        synchronize_external_edit(dir, &project, &current_version).map_err(CommitError::Store)?;

    // Applying before the rebase decision deliberately surfaces a real bad op before a stale-base conflict.
    let mut candidate = project.clone();
    let mut inverses = Vec::new();
    let mut ours = Vec::new();
    for op in &ops {
        let applied = apply(&mut candidate, op).map_err(CommitError::Op)?;
        inverses.splice(0..0, applied.inverse);
        ours.extend(applied.footprints);
    }
    ours.sort();
    ours.dedup();
    let stale = base_version != current_version;
    let intervening = if stale {
        let Some(records) = records_since_from(&records, base_version) else {
            return Err(CommitError::Conflict {
                current_version,
                reason: "base version is not in local history".into(),
                intervening: Vec::new(),
            });
        };
        if records
            .last()
            .is_none_or(|record| record.version != current_version)
        {
            return Err(CommitError::Conflict {
                current_version,
                reason: "history does not reach the on-disk project".into(),
                intervening: records.iter().map(CommitSummary::from).collect(),
            });
        }
        let theirs: Vec<_> = records
            .iter()
            .flat_map(|record| record.footprints.iter().cloned())
            .collect();
        if !disjoint(&ours, &theirs) {
            return Err(CommitError::Conflict {
                current_version,
                reason: "operation footprints overlap an intervening commit".into(),
                intervening: records.iter().map(CommitSummary::from).collect(),
            });
        }
        records
    } else {
        Vec::new()
    };
    let bytes = serialize_project(&candidate).map_err(CommitError::Store)?;
    let summary = note.clone().unwrap_or_else(|| summary_for(&intervening));
    let record = CommitRecord {
        version: version_of(&bytes),
        parent: current_version,
        at: now(),
        author,
        ops,
        inverses,
        footprints: ours,
        rebased: stale,
        note,
        summary,
        external: false,
    };
    match persist_commit(dir, &old_bytes, &record, &bytes) {
        Ok(()) => {}
        Err(PersistError::BeforeLanding(error)) => return Err(CommitError::Store(error)),
        Err(PersistError::Landed(error)) => {
            return Err(CommitError::LandedWithoutLog {
                record: Box::new(record),
                error,
            });
        }
    }
    Ok(record)
}

pub fn undo(
    dir: &Path,
    base_version: &str,
    author: Author,
    steps: usize,
) -> Result<CommitRecord, CommitError> {
    if steps == 0 {
        return Err(CommitError::EmptyCommit);
    }
    repair_log_tail_for_dir(dir).map_err(CommitError::Store)?;
    let records = read_records(dir).map_err(CommitError::Store)?;
    let selected: Vec<_> = records
        .iter()
        .rev()
        .filter(|record| !record.external && record.author == author)
        .take(steps)
        .collect();
    if selected.len() != steps {
        return Err(CommitError::Conflict {
            current_version: open(dir).map_err(CommitError::Store)?.version,
            reason: "not enough commits by this author to undo".into(),
            intervening: Vec::new(),
        });
    }
    let ops = selected
        .into_iter()
        .flat_map(|record| record.inverses.clone())
        .collect();
    commit(
        dir,
        base_version,
        ops,
        author,
        Some(format!("undo {steps} commit(s)")),
    )
}

fn synchronize_external_edit(
    dir: &Path,
    actual: &Project,
    current_version: &str,
) -> Result<Vec<CommitRecord>, StoreError> {
    let mut records = read_records(dir)?;
    let Some(last) = records.last() else {
        return Ok(records);
    };
    if last.version == current_version {
        return Ok(records);
    }
    let expected = expected_after_last_record(dir, last).unwrap_or_else(|| actual.clone());
    let footprints = external_footprints(&expected, actual);
    let record = CommitRecord {
        version: current_version.into(),
        parent: last.version.clone(),
        at: now(),
        author: Author::Human,
        ops: Vec::new(),
        inverses: Vec::new(),
        footprints,
        rebased: false,
        note: None,
        summary: "external edit".into(),
        external: true,
    };
    append_record(dir, &record)?;
    records.push(record);
    Ok(records)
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
    let history = dir.join("history");
    let archive = history.join(format!("archive-{}.json", record.parent));
    if !archive.exists() {
        write_new_file_sync(&archive, old_bytes).map_err(PersistError::BeforeLanding)?;
    }
    File::open(&history)
        .and_then(|file| file.sync_all())
        .map_err(StoreError::Io)
        .map_err(PersistError::BeforeLanding)?;
    write_atomic(dir, new_bytes).map_err(PersistError::BeforeLanding)?;
    append_record(dir, record).map_err(PersistError::Landed)?;
    let count = read_records(dir).map_err(PersistError::Landed)?.len();
    if count % 50 == 0 {
        write_new_file_sync(&history.join(format!("snapshot-{count}.json")), new_bytes)
            .map_err(PersistError::Landed)?;
    }
    Ok(())
}

fn write_atomic(dir: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let tmp = dir.join("project.json.tmp");
    match tmp.symlink_metadata() {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            fs::remove_file(&tmp)?
        }
        Ok(_) => {
            return Err(StoreError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid project temporary file",
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(StoreError::Io(error)),
    }
    write_new_file_sync(&tmp, bytes)?;
    fs::rename(&tmp, project_path(dir))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub(crate) fn read_project_unvalidated(dir: &Path) -> Result<(Project, Vec<u8>), StoreError> {
    let path = project_path(dir);
    if !path.exists() {
        return Err(StoreError::NotAProject(path));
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
    let issues = validate(&project);
    if issues.is_empty() {
        Ok((project, bytes))
    } else {
        Err(StoreError::Invalid(issues))
    }
}
fn serialize_project(project: &Project) -> Result<Vec<u8>, StoreError> {
    let mut bytes = project
        .to_pretty_json()
        .map_err(|error| StoreError::InvalidJson {
            path: PathBuf::from(PROJECT_FILE),
            message: error.to_string(),
        })?
        .into_bytes();
    bytes.push(b'\n');
    Ok(bytes)
}
fn write_gitignore(dir: &Path) -> Result<(), StoreError> {
    let path = dir.join(".gitignore");
    if !path.exists() {
        write_new_file_sync(&path, b"history/\n.cache/\n.lock\n")?;
    }
    Ok(())
}
fn ensure_project_directories(dir: &Path) -> Result<(), StoreError> {
    for name in ["sources", "history", ".cache"] {
        let path = dir.join(name);
        if !path.exists() {
            fs::create_dir(&path)?;
        } else {
            ensure_real_directory(&path)?;
        }
    }
    Ok(())
}
pub(crate) fn ensure_real_directory(path: &Path) -> Result<(), StoreError> {
    let metadata = path.symlink_metadata()?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        Err(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected real directory: {}", path.display()),
        )))
    } else {
        Ok(())
    }
}
pub(crate) fn reject_symlink(path: &Path) -> Result<(), StoreError> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing symlink: {}", path.display()),
        ))),
        Ok(_) | Err(_) => Ok(()),
    }
}
fn write_new_file_sync(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
fn project_path(dir: &Path) -> PathBuf {
    dir.join(PROJECT_FILE)
}
fn now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}
fn summary_for(intervening: &[CommitRecord]) -> String {
    if intervening.is_empty() {
        "project update".into()
    } else {
        "rebased project update".into()
    }
}

fn expected_after_last_record(dir: &Path, record: &CommitRecord) -> Option<Project> {
    let bytes = fs::read(
        dir.join("history")
            .join(format!("archive-{}.json", record.parent)),
    )
    .ok()?;
    let mut project: Project = serde_json::from_slice(&bytes).ok()?;
    for op in &record.ops {
        apply(&mut project, op).ok()?;
    }
    Some(project)
}

fn external_footprints(expected: &Project, actual: &Project) -> Vec<String> {
    let before = serde_json::to_value(expected).unwrap_or(Value::Null);
    let after = serde_json::to_value(actual).unwrap_or(Value::Null);
    let (Value::Object(before), Value::Object(after)) = (before, after) else {
        return vec!["project".into()];
    };
    let mut footprints = Vec::new();
    for key in before.keys().chain(after.keys()) {
        if before.get(key) == after.get(key) {
            continue;
        }
        match key.as_str() {
            "scenes" => footprints.extend(changed_ids(before.get(key), after.get(key), "scene")),
            "cuts" => footprints.extend(changed_ids(before.get(key), after.get(key), "cut")),
            "stickies" => footprints.extend(changed_ids(before.get(key), after.get(key), "sticky")),
            "layout" => footprints.push("layout".into()),
            field => footprints.push(format!("project/{field}")),
        }
    }
    footprints.sort();
    footprints.dedup();
    if footprints.is_empty() {
        vec!["project".into()]
    } else {
        footprints
    }
}

fn changed_ids(before: Option<&Value>, after: Option<&Value>, kind: &str) -> Vec<String> {
    let mut values = std::collections::BTreeMap::new();
    for value in [before, after]
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
    {
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            values.entry(id.to_owned()).or_insert((None, None));
        }
    }
    for (side, value) in [(0, before), (1, after)] {
        for item in value.and_then(Value::as_array).into_iter().flatten() {
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                let pair = values.entry(id.to_owned()).or_insert((None, None));
                if side == 0 {
                    pair.0 = Some(item);
                } else {
                    pair.1 = Some(item);
                }
            }
        }
    }
    values
        .into_iter()
        .filter_map(|(id, pair)| (pair.0 != pair.1).then_some(format!("{kind}/{id}")))
        .collect()
}
