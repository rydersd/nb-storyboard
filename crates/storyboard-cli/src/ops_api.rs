use std::path::{Path, PathBuf};
#[cfg(feature = "render")]
use std::{
    fs::{self, OpenOptions},
    io::Write,
};

use serde_json::{Map, Value, json};
#[cfg(feature = "render")]
use sha2::{Digest, Sha256};
use storyboard_core::{
    Author, CompileError, Cut, Format, Issue, Layer, Occurrence, OccurrencePatch, Op, OpError, Pin,
    Position, Source, Sticky, StickyFilter, StickyKind, TextField, Timing, frames_of,
};
#[cfg(feature = "render")]
use storyboard_core::{RenderOptions, render_frame, render_height};
#[cfg(feature = "render")]
use storyboard_store::workspace::ensure_snapshots_directory;
use storyboard_store::{
    CommitError, CommitRecord, Loaded, StoreError, commit, create, history, index, open,
    open_workspace, records_since,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[derive(Debug)]
pub enum ApiError {
    Commit(Box<CommitError>),
    Store(Box<StoreError>),
    NotFound(String),
    Media(String),
    Render(String),
    Validation(Vec<Issue>),
}

impl From<CommitError> for ApiError {
    fn from(error: CommitError) -> Self {
        Self::Commit(Box::new(error))
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        Self::Store(Box::new(error))
    }
}

pub struct ErrorResponse {
    pub exit_code: i32,
    pub body: Value,
}

pub struct NewProject {
    pub dir: PathBuf,
    pub title: String,
    pub fps: u32,
    pub format: Format,
}

pub struct CommitOps {
    pub dir: PathBuf,
    pub base: String,
    pub ops: Vec<Op>,
    pub author: Author,
}

pub struct ApplyOps {
    pub dir: PathBuf,
    pub base: String,
    pub ops: Vec<Op>,
    pub author: Author,
}

pub struct BranchCut {
    pub dir: PathBuf,
    pub base: String,
    pub from: String,
    pub id: String,
    pub name: String,
    pub author: Author,
}

pub struct InsertSceneAfter {
    pub dir: PathBuf,
    pub base: String,
    pub cut: String,
    pub after: String,
    pub scene: String,
    pub take: String,
    pub author: Author,
}

pub struct Resequence {
    pub dir: PathBuf,
    pub base: String,
    pub cut: String,
    pub occurrences: Vec<String>,
    pub author: Author,
}

pub struct SwapTake {
    pub dir: PathBuf,
    pub base: String,
    pub cut: String,
    pub occurrence: String,
    pub take: String,
    pub author: Author,
}

pub struct RemoveOccurrence {
    pub dir: PathBuf,
    pub base: String,
    pub cut: String,
    pub occurrence: String,
    pub author: Author,
}

pub struct SetText {
    pub dir: PathBuf,
    pub base: String,
    pub scene: String,
    pub take: String,
    pub field: TextField,
    pub value: String,
    pub author: Author,
}

pub struct SetLayer {
    pub dir: PathBuf,
    pub base: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub layer: String,
    pub patch: Map<String, Value>,
    pub author: Author,
}

pub struct AddLayer {
    pub dir: PathBuf,
    pub base: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub index: usize,
    pub layer: Layer,
    pub author: Author,
}

pub struct RemoveLayer {
    pub dir: PathBuf,
    pub base: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub layer: String,
    pub author: Author,
}

pub struct DuplicateTake {
    pub dir: PathBuf,
    pub base: String,
    pub scene: String,
    pub take: String,
    pub id: String,
    pub name: String,
    pub author: Author,
}

pub struct AddSticky {
    pub dir: PathBuf,
    pub base: String,
    pub text: String,
    pub kind: StickyKind,
    pub pin: Pin,
    pub x: f64,
    pub y: f64,
    pub author: Author,
}

pub struct ResolveSticky {
    pub dir: PathBuf,
    pub base: String,
    pub id: String,
    pub answer: Option<String>,
    pub author: Author,
}

#[cfg(feature = "render")]
pub struct FrameImage {
    pub dir: PathBuf,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub width: u32,
    pub out: Option<PathBuf>,
}

pub fn new_project(args: NewProject) -> Result<Value, ApiError> {
    let loaded = create(&args.dir, &args.title, args.fps, args.format)?;
    Ok(json!({ "version": loaded.version }))
}

pub fn describe_project(dir: &Path) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    Ok(with_version(
        storyboard_core::project(&loaded.project),
        loaded.version,
    ))
}

pub fn describe_cut(dir: &Path, cut: Option<&str>) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    let cut = cut.unwrap_or(&loaded.project.root_cut);
    match storyboard_core::cut(&loaded.project, cut) {
        Ok(value) => Ok(with_version(value, loaded.version)),
        Err(CompileError::MissingCut(_)) => Err(ApiError::NotFound(format!("cut/{cut}"))),
        Err(_) => Err(validation("cut", "cut cannot be described")),
    }
}

pub fn describe_scene(dir: &Path, scene: &str) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    storyboard_core::scene(&loaded.project, scene)
        .map(|value| with_version(value, loaded.version))
        .ok_or_else(|| ApiError::NotFound(format!("scene/{scene}")))
}

pub fn describe_frame(
    dir: &Path,
    scene: &str,
    take: &str,
    keyframe: &str,
) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    storyboard_core::frame(&loaded.project, scene, take, keyframe)
        .map(|value| with_version(value, loaded.version))
        .ok_or_else(|| ApiError::NotFound(format!("kf/{scene}/{take}/{keyframe}")))
}

pub fn stickies(dir: &Path, filter: StickyFilter) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    Ok(json!({
        "version": loaded.version,
        "stickies": storyboard_core::stickies(&loaded.project, &filter),
    }))
}

pub fn list_projects(workspace: &Path) -> Result<Value, ApiError> {
    let workspace = open_workspace(workspace)?;
    serde_json::to_value(index(&workspace))
        .map_err(|error| validation("response", error.to_string()))
}

pub fn history_for(dir: &Path, limit: usize, full: bool) -> Result<Value, ApiError> {
    let project = dir.join("project.json");
    if !project.is_file() {
        return Err(StoreError::NotAProject(project).into());
    }
    let records = history(dir, limit)?;
    if full {
        serde_json::to_value(records).map_err(|error| validation("response", error.to_string()))
    } else {
        Ok(commit_summaries(&records))
    }
}

#[cfg(feature = "render")]
pub fn frame_image(args: FrameImage) -> Result<Value, ApiError> {
    if !(1..=8192).contains(&args.width) {
        return Err(validation("width", "width must be between 1 and 8192"));
    }
    let loaded = open(&args.dir)?;
    if let Some(path) = &args.out {
        validate_frame_output(&loaded.dir, path)?;
    }
    let bytes = render_frame(
        &loaded.project,
        &args.dir,
        &args.scene,
        &args.take,
        &args.keyframe,
        &RenderOptions { width: args.width },
    )
    .map_err(map_render_error)?;
    let height = render_height(
        args.width,
        loaded.project.format.width,
        loaded.project.format.height,
    )
    .map_err(map_render_error)?;
    let wrote_explicit_path = args.out.is_some();
    let path = match &args.out {
        Some(path) => path.clone(),
        None => ensure_snapshots_directory(&args.dir)?.join(format!(
            "snapshot-{}-{}-{}.png",
            snapshot_key(&args.scene, &args.take, &args.keyframe),
            args.width,
            &loaded.version[..8]
        )),
    };
    if wrote_explicit_path && let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(storyboard_store::StoreError::from)?;
    }
    let tmp = path.with_extension(format!("png.{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(storyboard_store::StoreError::from)?;
    let result = file.write_all(&bytes);
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(storyboard_store::StoreError::from(error).into());
    }
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(storyboard_store::StoreError::from(error).into());
    }
    Ok(json!({
        "path": path,
        "width": args.width,
        "height": height,
        "version": loaded.version,
    }))
}

pub fn commit_ops(args: CommitOps) -> Result<Value, ApiError> {
    let disk_project = contains_restore_sticky(&args.ops)
        .then(|| open(&args.dir).map(|loaded| loaded.project))
        .transpose()?;
    validate_commit_authorship(&args.author, disk_project.as_ref(), &args.ops)?;
    let record = commit(&args.dir, &args.base, args.ops, args.author)?;
    record_value(record)
}

fn contains_restore_sticky(ops: &[Op]) -> bool {
    ops.iter().any(|op| match op {
        Op::RestoreSticky { .. } => true,
        Op::Batch { ops } => contains_restore_sticky(ops),
        _ => false,
    })
}

fn validate_commit_authorship(
    author: &Author,
    disk_project: Option<&storyboard_core::Project>,
    ops: &[Op],
) -> Result<(), ApiError> {
    fn agent_owns(author: &Author, sticky: &storyboard_core::Sticky) -> bool {
        matches!(author, Author::Agent { name } if sticky.author == (Author::Agent { name: name.clone() }))
    }

    fn reject_forged_sticky() -> ApiError {
        validation(
            "ops",
            "agent commits may only add stickies under their own author",
        )
    }

    fn inspect(
        author: &Author,
        disk_project: Option<&storyboard_core::Project>,
        op: &Op,
    ) -> Result<(), ApiError> {
        match op {
            Op::AddSticky { sticky, .. } => {
                if matches!(author, Author::Agent { .. }) && !agent_owns(author, sticky) {
                    return Err(reject_forged_sticky());
                }
            }
            Op::SetSticky { patch, .. } if patch.contains_key("author") => {
                return Err(validation("ops", "sticky authors cannot be patched"));
            }
            Op::RestoreSticky { sticky } => {
                if matches!(author, Author::Agent { .. }) {
                    let stored = disk_project.and_then(|project| {
                        project
                            .stickies
                            .iter()
                            .find(|existing| existing.id == sticky.id)
                    });
                    let allowed = match stored {
                        Some(existing) => existing.author == sticky.author,
                        None => agent_owns(author, sticky),
                    };
                    if !allowed {
                        return Err(reject_forged_sticky());
                    }
                }
            }
            Op::ResolveSticky {
                answer: Some(answer),
                ..
            } => {
                if !matches!(answer.kind, storyboard_core::StickyKind::Answer) {
                    return Err(validation("ops", "resolved answers must have answer kind"));
                }
                if matches!(author, Author::Agent { .. }) && !agent_owns(author, answer) {
                    return Err(reject_forged_sticky());
                }
            }
            Op::Batch { ops } => {
                for nested in ops {
                    inspect(author, disk_project, nested)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    for op in ops {
        inspect(author, disk_project, op)?;
    }
    Ok(())
}

fn commit_summaries(records: &[CommitRecord]) -> Value {
    Value::Array(records.iter().map(commit_summary).collect())
}

fn commit_summary(record: &CommitRecord) -> Value {
    json!({
        "version": record.version,
        "parent": record.parent,
        "at": record.at,
        "author": record.author,
        "rebased": record.rebased,
        "ops": record.ops.iter().map(|op| {
            let encoded = serde_json::to_value(op).expect("operations always serialize");
            let kind = encoded
                .get("op")
                .and_then(Value::as_str)
                .expect("operation serialization includes its tag");
            json!({
                "kind": kind,
                "footprints": storyboard_core::footprints(op)
                    .into_iter()
                    .map(|footprint| footprint.0)
                    .collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    })
}

#[cfg(feature = "render")]
fn snapshot_key(scene: &str, take: &str, keyframe: &str) -> String {
    use std::fmt::Write as _;

    let mut digest = Sha256::new();
    for value in [scene, take, keyframe] {
        digest.update(value.len().to_be_bytes());
        digest.update(value.as_bytes());
    }
    let mut encoded = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(&mut encoded, "{byte:02x}").expect("writing to a string cannot fail");
    }
    encoded
}

#[cfg(feature = "render")]
fn validate_frame_output(project: &Path, output: &Path) -> Result<(), ApiError> {
    let project = project.canonicalize().map_err(StoreError::from)?;
    let output = resolve_for_creation(output)?;
    let cache = project.join(".cache");
    if output.starts_with(&project) && !output.starts_with(&cache) {
        return Err(validation(
            "out",
            "frame output inside the project must be under .cache",
        ));
    }
    Ok(())
}

#[cfg(feature = "render")]
fn resolve_for_creation(path: &Path) -> Result<PathBuf, ApiError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(StoreError::from)?
            .join(path)
    };
    let mut cursor = absolute.as_path();
    let mut suffix = Vec::new();
    while !cursor.exists() {
        let component = cursor
            .components()
            .next_back()
            .ok_or_else(|| validation("out", "output path has no existing ancestor"))?;
        match component {
            std::path::Component::Normal(name) => suffix.push(name.to_os_string()),
            std::path::Component::ParentDir => suffix.push("..".into()),
            std::path::Component::CurDir => suffix.push(".".into()),
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                return Err(validation("out", "output path has no existing ancestor"));
            }
        }
        cursor = cursor
            .parent()
            .ok_or_else(|| validation("out", "output path has no existing ancestor"))?;
    }
    if suffix.iter().any(|component| component == "..") {
        return Err(validation(
            "out",
            "output path may not contain unresolved parent segments",
        ));
    }
    let mut resolved = cursor.canonicalize().map_err(StoreError::from)?;
    for component in suffix.into_iter().rev() {
        resolved.push(component);
    }
    Ok(resolved)
}

pub fn apply_ops(args: ApplyOps) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: args.ops,
        author: args.author,
    })
}

pub fn resequence(args: Resequence) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::ReorderCut {
            cut_id: args.cut,
            order: args.occurrences,
        }],
        author: args.author,
    })
}

pub fn swap_take(args: SwapTake) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::SetOccurrence {
            cut_id: args.cut,
            occurrence_id: args.occurrence,
            patch: OccurrencePatch {
                take_id: Some(args.take),
                ..Default::default()
            },
        }],
        author: args.author,
    })
}

pub fn remove_occurrence(args: RemoveOccurrence) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::RemoveOccurrence {
            cut_id: args.cut,
            occurrence_id: args.occurrence,
        }],
        author: args.author,
    })
}

pub fn set_text(args: SetText) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::SetTakeText {
            scene_id: args.scene,
            take_id: args.take,
            field: args.field,
            value: args.value,
        }],
        author: args.author,
    })
}

pub fn set_layer(args: SetLayer) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::SetLayer {
            scene_id: args.scene,
            take_id: args.take,
            keyframe_id: args.keyframe,
            layer_id: args.layer,
            patch: args.patch,
        }],
        author: args.author,
    })
}

pub fn add_layer(args: AddLayer) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::AddLayer {
            scene_id: args.scene,
            take_id: args.take,
            keyframe_id: args.keyframe,
            index: args.index,
            layer: args.layer,
        }],
        author: args.author,
    })
}

pub fn remove_layer(args: RemoveLayer) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::RemoveLayer {
            scene_id: args.scene,
            take_id: args.take,
            keyframe_id: args.keyframe,
            layer_id: args.layer,
        }],
        author: args.author,
    })
}

pub fn duplicate_take(args: DuplicateTake) -> Result<Value, ApiError> {
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::DuplicateTake {
            scene_id: args.scene,
            from_take: args.take,
            take_id: args.id,
            name: args.name,
        }],
        author: args.author,
    })
}

pub fn branch_cut(args: BranchCut) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let source = loaded
        .project
        .cuts
        .iter()
        .find(|cut| cut.id == args.from)
        .ok_or_else(|| {
            lookup_failure(&args.dir, &args.base, &loaded, format!("cut/{}", args.from))
        })?;
    let source_position = loaded.project.layout.positions.get(&source.id).cloned();
    let cut = Cut {
        id: args.id.clone(),
        name: args.name,
        items: source
            .items
            .iter()
            .cloned()
            .map(|mut occurrence| {
                occurrence.id = format!("occ-{}", Uuid::new_v4());
                occurrence
            })
            .collect(),
    };
    let position = source_position.map_or(Position { x: 300.0, y: 0.0 }, |source| Position {
        x: source.x + 300.0,
        y: source.y,
    });
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![
            Op::AddCut { cut, index: None },
            Op::MoveNode {
                node_id: args.id,
                position,
            },
        ],
        author: args.author,
    })
}

pub fn insert_scene_after(args: InsertSceneAfter) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let cut = loaded
        .project
        .cuts
        .iter()
        .find(|cut| cut.id == args.cut)
        .ok_or_else(|| {
            lookup_failure(&args.dir, &args.base, &loaded, format!("cut/{}", args.cut))
        })?;
    let index = if args.after == "start" {
        0
    } else {
        cut.items
            .iter()
            .position(|occurrence| occurrence.id == args.after)
            .map(|index| index + 1)
            .ok_or_else(|| {
                lookup_failure(
                    &args.dir,
                    &args.base,
                    &loaded,
                    format!("occ/{}/{}", args.cut, args.after),
                )
            })?
    };
    let take = loaded
        .project
        .scenes
        .iter()
        .find(|scene| scene.id == args.scene)
        .and_then(|scene| scene.takes.iter().find(|take| take.id == args.take))
        .ok_or_else(|| {
            lookup_failure(
                &args.dir,
                &args.base,
                &loaded,
                format!("take/{}/{}", args.scene, args.take),
            )
        })?;
    let occurrence = Occurrence {
        id: format!("occ-{}", Uuid::new_v4()),
        source: Source::Scene {
            scene_id: args.scene,
            take_id: args.take,
        },
        in_frame: 0,
        out_frame: None,
        timing: Timing::Ripple,
        slot_frames: frames_of(take.body.duration, loaded.project.fps),
    };
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::InsertOccurrence {
            cut_id: args.cut,
            index,
            occurrence,
        }],
        author: args.author,
    })
}

pub fn add_sticky(args: AddSticky) -> Result<Value, ApiError> {
    let sticky = new_sticky(
        args.text,
        args.kind,
        args.pin,
        args.x,
        args.y,
        args.author.clone(),
    )?;
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::AddSticky {
            sticky,
            index: None,
        }],
        author: args.author,
    })
}

pub fn resolve_sticky(args: ResolveSticky) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let question = loaded
        .project
        .stickies
        .iter()
        .find(|sticky| sticky.id == args.id)
        .ok_or_else(|| {
            lookup_failure(
                &args.dir,
                &args.base,
                &loaded,
                format!("sticky/{}", args.id),
            )
        })?;
    let answer = args
        .answer
        .map(|text| {
            new_sticky(
                text,
                StickyKind::Answer,
                question.pinned_to.clone(),
                0.0,
                0.0,
                args.author.clone(),
            )
        })
        .transpose()?;
    commit_ops(CommitOps {
        dir: args.dir,
        base: args.base,
        ops: vec![Op::ResolveSticky {
            sticky_id: args.id,
            answer,
        }],
        author: args.author,
    })
}

pub fn map_commit_error(error: &CommitError) -> ErrorResponse {
    match error {
        CommitError::EmptyCommit => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "empty_commit" } }),
        },
        CommitError::Conflict {
            current_version,
            intervening,
            overlapping,
        } => ErrorResponse {
            exit_code: 3,
            body: json!({
                "error": {
                    "kind": "conflict",
                    "current_version": current_version,
                    "intervening": commit_summaries(intervening),
                    "overlapping": overlapping.iter().map(|footprint| &footprint.0).collect::<Vec<_>>(),
                }
            }),
        },
        CommitError::LandedWithoutLog { record, error } => ErrorResponse {
            exit_code: 4,
            body: json!({
                "error": { "kind": "landed_without_log", "message": store_message(error), "retry": false },
                "record": record,
            }),
        },
        CommitError::Op(error) => map_op_error(error),
        CommitError::Store(error) => map_store_error(error),
    }
}

pub fn map_api_error(error: ApiError) -> ErrorResponse {
    match error {
        ApiError::Commit(error) => map_commit_error(&error),
        ApiError::Store(error) => map_store_error(&error),
        ApiError::NotFound(id) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "not_found", "id": id } }),
        },
        ApiError::Media(message) => error_response("media", message),
        ApiError::Render(message) => error_response("render", message),
        ApiError::Validation(issues) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": issues } }),
        },
    }
}

fn record_value(record: CommitRecord) -> Result<Value, ApiError> {
    serde_json::to_value(record).map_err(|error| validation("response", error.to_string()))
}

fn with_version(mut value: Value, version: String) -> Value {
    value
        .as_object_mut()
        .expect("core describe values are JSON objects")
        .insert("version".into(), Value::String(version));
    value
}

pub fn parse_author(value: String) -> Result<Author, ApiError> {
    let author = match value.strip_prefix("agent:") {
        Some(name) => Author::Agent { name: name.into() },
        None if value == "human" => Author::Human,
        None => return Err(validation("author", "author must be human or agent:NAME")),
    };
    storyboard_core::validate_author(&author).map_err(|message| validation("author", message))?;
    Ok(author)
}

pub fn parse_kind(value: Option<String>) -> Result<Option<StickyKind>, ApiError> {
    value
        .map(|value| {
            serde_json::from_value(Value::String(value))
                .map_err(|error| validation("kind", error.to_string()))
        })
        .transpose()
}

pub fn parse_pin(value: Option<String>) -> Result<Pin, ApiError> {
    let Some(value) = value else {
        return Ok(Pin::None);
    };
    if value == "none" {
        return Ok(Pin::None);
    }
    let (kind, tail) = value.split_once(':').ok_or_else(|| {
        validation(
            "pin",
            "pin must be scene:S, occurrence:CUT/O, keyframe:S/T/K, or none",
        )
    })?;
    let parts = tail.split('/').map(str::to_owned).collect::<Vec<_>>();
    match (kind, parts.as_slice()) {
        ("scene", [id]) => Ok(Pin::Scene { id: id.clone() }),
        ("occurrence", [cut, id]) => Ok(Pin::Occurrence {
            cut: cut.clone(),
            id: id.clone(),
        }),
        ("keyframe", [scene, take, id]) => Ok(Pin::Keyframe {
            scene: scene.clone(),
            take: take.clone(),
            id: id.clone(),
        }),
        _ => Err(validation(
            "pin",
            "pin must be scene:S, occurrence:CUT/O, keyframe:S/T/K, or none",
        )),
    }
}

fn new_sticky(
    text: String,
    kind: StickyKind,
    pinned_to: Pin,
    x: f64,
    y: f64,
    author: Author,
) -> Result<Sticky, ApiError> {
    let created = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| validation("created", error.to_string()))?;
    Ok(Sticky {
        id: format!("sticky-{}", Uuid::new_v4()),
        text,
        color: "#ffff88".into(),
        x,
        y,
        width: 200.0,
        height: 120.0,
        author,
        kind,
        pinned_to,
        created,
        resolved: false,
    })
}

fn lookup_failure(dir: &Path, base: &str, loaded: &Loaded, id: String) -> ApiError {
    if loaded.version == base {
        return ApiError::NotFound(id);
    }
    let intervening = match records_since(dir, base) {
        Ok(records) => records.unwrap_or_default(),
        Err(error) => return ApiError::Store(Box::new(error)),
    };
    ApiError::Commit(Box::new(CommitError::Conflict {
        current_version: loaded.version.clone(),
        intervening,
        overlapping: Vec::new(),
    }))
}

pub fn validation(path: impl Into<String>, message: impl Into<String>) -> ApiError {
    ApiError::Validation(vec![Issue {
        path: path.into(),
        message: message.into(),
    }])
}

fn map_op_error(error: &OpError) -> ErrorResponse {
    match error {
        OpError::NotFound(id) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "not_found", "id": id } }),
        },
        OpError::Validation(issues) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": issues } }),
        },
        OpError::Invalid(message) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": [{ "path": "operation", "message": message }] } }),
        },
        OpError::InUse { what, by } => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": [{ "path": what, "message": format!("in use by {}", by.join(", ")) }] } }),
        },
    }
}

fn map_store_error(error: &StoreError) -> ErrorResponse {
    match error {
        StoreError::NotAProject(path) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "not_found", "id": format!("project/{}", path.display()) } }),
        },
        StoreError::Invalid(issues) => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": issues } }),
        },
        StoreError::InvalidJson { path, message } => ErrorResponse {
            exit_code: 1,
            body: json!({ "error": { "kind": "validation", "issues": [{ "path": path.display().to_string(), "message": message }] } }),
        },
        StoreError::Locked | StoreError::Io(_) => error_response("store", store_message(error)),
    }
}

fn store_message(error: &StoreError) -> String {
    match error {
        StoreError::Invalid(_) => "project validation failed".into(),
        _ => error.to_string(),
    }
}

fn error_response(kind: &str, message: String) -> ErrorResponse {
    ErrorResponse {
        exit_code: 1,
        body: json!({ "error": { "kind": kind, "message": message } }),
    }
}

#[cfg(feature = "render")]
fn map_render_error(error: storyboard_core::RenderError) -> ApiError {
    match error {
        storyboard_core::RenderError::Frame(scene, take, keyframe) => {
            ApiError::NotFound(format!("kf/{scene}/{take}/{keyframe}"))
        }
        storyboard_core::RenderError::Media(_) => ApiError::Media(error.to_string()),
        storyboard_core::RenderError::Render(_) => ApiError::Render(error.to_string()),
    }
}
