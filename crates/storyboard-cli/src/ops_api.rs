use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

use serde_json::{Map, Value, json};
use storyboard_core::{
    AgentAuthor, Author, Format, Op, OpError, Pin, Project, RenderMode, ValidationIssue,
    compile_active, compile_cut, render_cut_sheet, render_panel,
};
use storyboard_store::{CommitError, StoreError, commit, create, open, undo};

use crate::args::{CutSheetArgs, PanelImageArgs};

#[derive(Debug)]
pub enum ApiError {
    MissingBaseVersion,
    Authorship { message: String },
    Usage { message: String },
    Validation { message: String, valid: Vec<String> },
    Op(OpError),
    Commit(CommitError),
    Store(StoreError),
    Render(storyboard_core::RenderError),
    Compile(storyboard_core::CompileError),
}
impl From<OpError> for ApiError {
    fn from(value: OpError) -> Self {
        Self::Op(value)
    }
}
impl From<CommitError> for ApiError {
    fn from(value: CommitError) -> Self {
        Self::Commit(value)
    }
}
impl From<StoreError> for ApiError {
    fn from(value: StoreError) -> Self {
        Self::Store(value)
    }
}
impl From<storyboard_core::RenderError> for ApiError {
    fn from(value: storyboard_core::RenderError) -> Self {
        Self::Render(value)
    }
}
impl From<storyboard_core::CompileError> for ApiError {
    fn from(value: storyboard_core::CompileError) -> Self {
        Self::Compile(value)
    }
}

pub fn validation(message: impl Into<String>) -> ApiError {
    ApiError::Validation {
        message: message.into(),
        valid: Vec::new(),
    }
}
pub fn options(
    message: impl Into<String>,
    valid: impl IntoIterator<Item = impl Into<String>>,
) -> ApiError {
    ApiError::Validation {
        message: message.into(),
        valid: valid.into_iter().map(Into::into).collect(),
    }
}
pub fn author(value: Option<String>) -> Result<Author, ApiError> {
    let value = value
        .or_else(|| std::env::var("NB_AUTHOR").ok())
        .ok_or_else(|| ApiError::Validation {
            message: "a write needs --author or NB_AUTHOR".into(),
            valid: vec!["human".into(), "agent:NAME".into()],
        })?;
    if value == "human" {
        return Ok(Author::Human);
    }
    let Some(name) = value.strip_prefix("agent:") else {
        return Err(options(
            "author must be human or agent:NAME",
            ["human", "agent:NAME"],
        ));
    };
    if name.is_empty() {
        return Err(validation("agent author name must not be empty"));
    }
    Ok(Author::Agent {
        agent: AgentAuthor {
            name: name.into(),
            extra: Default::default(),
        },
        extra: Default::default(),
    })
}
pub fn create_project(
    dir: &Path,
    title: &str,
    fps: u32,
    width: u32,
    height: u32,
) -> Result<Value, ApiError> {
    let loaded = create(
        dir,
        title,
        fps,
        Format {
            width,
            height,
            extra: Default::default(),
        },
    )?;
    Ok(json!({"version": loaded.version, "title": loaded.project.title}))
}
pub fn commit_ops(
    dir: &Path,
    base_version: &str,
    ops: Vec<Op>,
    author: Author,
    note: Option<String>,
) -> Result<Value, ApiError> {
    for op in &ops {
        op.check_public()?;
        if op
            .sticky_authors()
            .into_iter()
            .any(|sticky_author| sticky_author != &author)
        {
            return Err(ApiError::Authorship {
                message: "a write may only create stickies under its own author".into(),
            });
        }
    }
    let before = project_ids(&open(dir)?.project);
    let record = commit(dir, base_version, ops, author, note)?;
    let after = project_ids(&open(dir)?.project);
    let ids = created_ids(&before, &after);
    Ok(
        json!({ "version": record.version, "summary": record.summary, "rebased": record.rebased, "ids": ids }),
    )
}
pub fn undo_ops(
    dir: &Path,
    base_version: &str,
    author: Author,
    steps: usize,
) -> Result<Value, ApiError> {
    let record = undo(dir, base_version, author, steps)?;
    Ok(json!({ "version": record.version, "summary": record.summary, "rebased": record.rebased }))
}

pub fn parse_pin(value: &str) -> Result<Pin, ApiError> {
    Pin::parse(value).map_err(|message| {
        options(
            message,
            [
                "none",
                "scene:S",
                "shot:H",
                "take:H/T",
                "panel:H/T/P",
                "layer:H/T/P/L",
                "clip:C/K",
            ],
        )
    })
}

pub fn target(
    project: &Project,
    shot: Option<String>,
    take: Option<String>,
    panel: Option<String>,
    at: Option<&str>,
) -> Result<(String, String, String), ApiError> {
    if let Some(at) = at {
        if shot.is_some() || take.is_some() || panel.is_some() {
            return Err(validation(
                "--at cannot be combined with --shot, --take, or --panel",
            ));
        }
        let (position, panel_selector) = at
            .split_once('/')
            .map_or((at, None), |(position, panel)| (position, Some(panel)));
        let position: usize = position
            .parse()
            .map_err(|_| validation("--at starts at 1 and may use POSITION/PANEL"))?;
        let sequence = compile_active(project)?;
        let range = format!("1..={}", sequence.items.len());
        let item = position
            .checked_sub(1)
            .and_then(|index| sequence.items.get(index))
            .ok_or_else(|| {
                options(
                    "--at is beyond the active sequence",
                    [range.as_str(), "POSITION/PANEL"],
                )
            })?;
        let take_object = project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .find(|candidate| candidate.id == item.shot)
            .and_then(|shot| {
                shot.takes
                    .iter()
                    .find(|candidate| candidate.id == item.take)
            })
            .ok_or_else(|| validation("selected sequence item has no take"))?;
        let panel = match panel_selector {
            None => take_object.panels.first(),
            Some(selector) => selector
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| take_object.panels.get(index))
                .or_else(|| {
                    take_object
                        .panels
                        .iter()
                        .find(|candidate| candidate.id == selector)
                }),
        }
        .ok_or_else(|| {
            options(
                "selected sequence item has no matching panel",
                take_object.panels.iter().map(|panel| panel.id.as_str()),
            )
        })?;
        return Ok((item.shot.clone(), item.take.clone(), panel.id.clone()));
    }
    match (shot, take, panel) {
        (Some(shot), Some(take), Some(panel)) => {
            let resolved_panel = project
                .scenes
                .iter()
                .flat_map(|scene| &scene.shots)
                .find(|candidate| candidate.id == shot)
                .and_then(|shot| shot.takes.iter().find(|candidate| candidate.id == take))
                .and_then(|take| {
                    take.panels
                        .iter()
                        .find(|candidate| candidate.id == panel)
                        .map(|panel| panel.id.clone())
                        .or_else(|| {
                            panel
                                .strip_prefix("panel-")
                                .and_then(|index| index.parse::<usize>().ok())
                                .and_then(|index| index.checked_sub(1))
                                .and_then(|index| take.panels.get(index))
                                .map(|panel| panel.id.clone())
                        })
                })
                .unwrap_or(panel);
            Ok((shot, take, resolved_panel))
        }
        _ => Err(validation(
            "provide --shot, --take, and --panel, or provide --at",
        )),
    }
}

pub fn show(dir: &Path, cut: Option<&str>) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    if let Some(cut) = cut
        && !loaded
            .project
            .cuts
            .iter()
            .any(|candidate| candidate.id == cut)
    {
        let valid: Vec<_> = loaded
            .project
            .cuts
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect();
        return Err(options(
            "unknown cut",
            if valid.is_empty() {
                vec!["no cuts defined"]
            } else {
                valid
            },
        ));
    }
    let sequence = match cut {
        Some(cut) => compile_cut(&loaded.project, cut)?,
        None => compile_active(&loaded.project)?,
    };
    let shots: Vec<_> = sequence.items.iter().enumerate().map(|(index, item)| {
        let shot = loaded.project.scenes.iter().flat_map(|scene| &scene.shots).find(|shot| shot.id == item.shot);
        json!({"position": index + 1, "start": item.start, "end": item.end, "shot": item.shot, "take": item.take, "title": shot.map(|shot| shot.title.clone()).unwrap_or_default(), "duration": shot.map(|shot| shot.duration).unwrap_or_default(), "offset": item.offset, "clip": item.clip})
    }).collect();
    let scenes: Vec<_> = loaded.project.scenes.iter().map(|scene| json!({"id": scene.id, "title": scene.title, "shots": scene.shots.iter().map(|shot| json!({"id": shot.id, "title": shot.title, "duration": shot.duration, "action": shot.action, "dialogue": shot.dialogue, "notes": shot.notes, "selected_take": shot.selected_take, "takes": shot.takes.iter().map(|take| json!({"id": take.id, "name": take.name, "panels": take.panels.len()})).collect::<Vec<_>>() })).collect::<Vec<_>>() })).collect();
    let warnings: Vec<_> = sequence
        .warnings
        .iter()
        .map(|warning| json!({"field": warning.field, "message": warning.message}))
        .collect();
    Ok(
        json!({"version": loaded.version, "cut": cut, "frames": sequence.frames, "scenes": scenes, "shots": shots, "stickies": loaded.project.stickies, "positions": loaded.project.layout.positions, "warnings": warnings}),
    )
}

pub fn panel_image(args: PanelImageArgs) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let (shot, take, panel) = target(
        &loaded.project,
        args.shot,
        args.take,
        args.panel,
        args.at.as_deref(),
    )?;
    let mode = match args.mode.as_str() {
        "stage" => RenderMode::Stage,
        "board" => RenderMode::Board,
        _ => return Err(options("mode must be stage or board", ["stage", "board"])),
    };
    let rendered = render_panel(
        &loaded.project,
        &args.dir,
        &shot,
        &take,
        &panel,
        args.width,
        mode,
    )?;
    let path = args.out.unwrap_or_else(|| {
        args.dir.join(".cache").join(format!(
            "panel-{}-{}-{}.png",
            encode_id(&shot),
            encode_id(&take),
            encode_id(&panel)
        ))
    });
    let path = checked_render_path(&args.dir, &path)?;
    fs::write(&path, rendered.png).map_err(StoreError::from)?;
    Ok(
        json!({"path": path, "width": rendered.width, "height": rendered.height, "warnings": rendered.warnings}),
    )
}

pub fn cut_sheet(args: CutSheetArgs) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    if let Some(cut) = args.cut.as_deref()
        && !loaded
            .project
            .cuts
            .iter()
            .any(|candidate| candidate.id == cut)
    {
        let valid: Vec<_> = loaded
            .project
            .cuts
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect();
        return Err(options(
            "unknown cut",
            if valid.is_empty() {
                vec!["no cuts defined"]
            } else {
                valid
            },
        ));
    }
    let sequence = match args.cut.as_deref() {
        Some(cut) => compile_cut(&loaded.project, cut)?,
        None => compile_active(&loaded.project)?,
    };
    let rendered = render_cut_sheet(&loaded.project, &args.dir, &sequence, args.width)?;
    let path = checked_render_path(&args.dir, &args.out)?;
    fs::write(&path, rendered.png).map_err(StoreError::from)?;
    Ok(
        json!({"path": path, "width": rendered.width, "height": rendered.height, "warnings": rendered.warnings}),
    )
}

pub fn schema(op: Option<&str>) -> Result<Value, ApiError> {
    let schema = serde_json::to_value(schemars::schema_for!(Op))
        .map_err(|error| validation(error.to_string()))?;
    if let Some(op) = op {
        let op = op.replace('-', "_");
        let variants = schema
            .get("oneOf")
            .and_then(Value::as_array)
            .ok_or_else(|| validation("operation schema has no variants"))?;
        let shape = variants
            .iter()
            .find(|shape| {
                shape
                    .get("properties")
                    .and_then(|properties| properties.get(&op))
                    .is_some()
            })
            .cloned()
            .ok_or_else(|| options("unknown operation", op_names()))?;
        return Ok(json!({"op": shape}));
    }
    let common = serde_json::to_value(schemars::schema_for!(storyboard_core::Layer))
        .map_err(|error| validation(error.to_string()))?;
    let layer = |required: Vec<&str>, properties: Value| {
        json!({
            "allOf": [common.clone()],
            "required": required,
            "properties": properties,
        })
    };
    let layers = json!({
        "image": layer(vec!["src"], json!({"src": {"type": "string"}, "fit": {"enum": ["contain", "cover", "fill"]}, "crop": {"type": "object"}})),
        "text": layer(vec!["text", "font_size", "weight", "align", "color"], json!({"text": {"type": "string"}, "font_size": {"type": "number"}, "weight": {"enum": ["regular", "bold"]}, "align": {"enum": ["left", "center", "right"]}, "color": {"type": "string"}})),
        "solid": layer(vec!["fill"], json!({"fill": {"type": "string"}})),
        "box": layer(Vec::new(), json!({})),
    });
    Ok(json!({"ops": schema, "layers": layers}))
}

pub fn pretty_show(value: &Value) -> String {
    let mut output = String::from("SCENES\n");
    for scene in value
        .get("scenes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        output.push_str(&format!(
            "\n{}  {}\n",
            scene["id"].as_str().unwrap_or("scene"),
            scene["title"].as_str().unwrap_or("")
        ));
        for shot in scene
            .get("shots")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            output.push_str(&format!(
                "  {}  {} ({:.2}s)\n",
                shot["id"].as_str().unwrap_or("shot"),
                shot["title"].as_str().unwrap_or(""),
                shot["duration"].as_f64().unwrap_or_default()
            ));
            if let Some(action) = shot["action"].as_str().filter(|value| !value.is_empty()) {
                output.push_str(&format!("    action: {action}\n"));
            }
            if let Some(dialogue) = shot["dialogue"].as_str().filter(|value| !value.is_empty()) {
                output.push_str(&format!("    dialogue: {dialogue}\n"));
            }
            if let Some(notes) = shot["notes"].as_str().filter(|value| !value.is_empty()) {
                output.push_str(&format!("    notes: {notes}\n"));
            }
            for take in shot
                .get("takes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                output.push_str(&format!(
                    "    take {}  {} ({} panels)\n",
                    take["id"].as_str().unwrap_or("take"),
                    take["name"].as_str().unwrap_or(""),
                    take["panels"].as_u64().unwrap_or_default()
                ));
            }
        }
    }
    let cut = value.get("cut").and_then(Value::as_str);
    output.push_str("\nSEQUENCE");
    if let Some(cut) = cut {
        output.push_str(&format!(" ({cut})"));
    }
    output.push('\n');
    for shot in value
        .get("shots")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        output.push_str(&format!(
            "  {}  {} / {}  frames {}..{}\n",
            shot["position"].as_u64().unwrap_or_default(),
            shot["shot"].as_str().unwrap_or("shot"),
            shot["take"].as_str().unwrap_or("take"),
            shot["start"].as_u64().unwrap_or_default(),
            shot["end"].as_u64().unwrap_or_default(),
        ));
    }
    output.push_str("STICKIES\n");
    for sticky in value
        .get("stickies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        output.push_str(&format!(
            "  {}  {}{}\n",
            sticky["id"].as_str().unwrap_or("sticky"),
            sticky["text"].as_str().unwrap_or(""),
            if sticky["resolved"].as_bool().unwrap_or(false) {
                " (resolved)"
            } else {
                ""
            }
        ));
    }
    output
}

fn op_names() -> Vec<&'static str> {
    vec![
        "add_scene",
        "remove_scene",
        "move_scene",
        "update_scene",
        "add_shot",
        "remove_shot",
        "move_shot",
        "update_shot",
        "add_take",
        "remove_take",
        "move_take",
        "update_take",
        "select_take",
        "duplicate_take",
        "add_panel",
        "remove_panel",
        "move_panel",
        "update_panel",
        "add_layer",
        "remove_layer",
        "move_layer",
        "update_layer",
        "add_sticky",
        "remove_sticky",
        "move_sticky",
        "update_sticky",
        "add_clip",
        "remove_clip",
        "reorder_clip",
        "update_clip",
        "add_cut",
        "update_cut",
        "remove_cut",
        "set_active_cut",
        "move_shot_between_scenes",
        "add_ref",
        "remove_ref",
        "resolve_sticky",
        "reply_sticky",
        "move_node",
    ]
}

fn checked_render_path(project: &Path, requested: &Path) -> Result<PathBuf, ApiError> {
    if requested
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(validation("render output may not contain .. segments"));
    }
    let requested = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(StoreError::from)?
            .join(requested)
    };
    let project_input = if project.is_absolute() {
        project.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(StoreError::from)?
            .join(project)
    };
    let project = fs::canonicalize(&project_input).map_err(StoreError::from)?;
    let parent = requested
        .parent()
        .ok_or_else(|| validation("render output has no parent directory"))?;
    let existing_parent = nearest_existing_ancestor(parent)?;
    let real_existing_parent = fs::canonicalize(existing_parent).map_err(StoreError::from)?;
    let cache = project.join(".cache");
    let cache_is_real = cache
        .symlink_metadata()
        .map(|metadata| !metadata.file_type().is_symlink())
        .unwrap_or(false);
    if !cache_is_real && requested.starts_with(project_input.join(".cache")) {
        return Err(validation("render output parent must not be a symlink"));
    }
    if has_project_ancestor(&real_existing_parent, &project)?
        && (!cache_is_real || !real_existing_parent.starts_with(&cache))
    {
        return Err(validation(
            "render output inside a project must be under a real .cache/ directory",
        ));
    }
    if requested
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(validation("render output must not be a symlink"));
    }
    if existing_output_aliases_protected_file(&project, &requested)? {
        return Err(validation(
            "render output must not overwrite project.json, history/, or sources/",
        ));
    }
    fs::create_dir_all(parent).map_err(StoreError::from)?;
    let real_parent = fs::canonicalize(parent).map_err(StoreError::from)?;
    if has_project_ancestor(&real_parent, &project)?
        && (!cache_is_real || !real_parent.starts_with(&cache))
    {
        return Err(validation(
            "render output inside a project must be under a real .cache/ directory",
        ));
    }
    if existing_output_aliases_protected_file(&project, &requested)? {
        return Err(validation(
            "render output must not overwrite project.json, history/, or sources/",
        ));
    }
    Ok(requested)
}

fn nearest_existing_ancestor(path: &Path) -> Result<&Path, ApiError> {
    path.ancestors()
        .find(|candidate| candidate.symlink_metadata().is_ok())
        .ok_or_else(|| validation("render output has no existing parent"))
}

fn has_project_ancestor(path: &Path, project: &Path) -> Result<bool, ApiError> {
    for ancestor in path.ancestors() {
        if same_filesystem_identity(ancestor, project)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(unix)]
fn same_filesystem_identity(left: &Path, right: &Path) -> Result<bool, ApiError> {
    use std::os::unix::fs::MetadataExt;

    let left = fs::metadata(left).map_err(StoreError::from)?;
    let right = fs::metadata(right).map_err(StoreError::from)?;
    Ok(left.dev() == right.dev() && left.ino() == right.ino())
}

#[cfg(not(unix))]
fn same_filesystem_identity(left: &Path, right: &Path) -> Result<bool, ApiError> {
    Ok(fs::canonicalize(left).map_err(StoreError::from)?
        == fs::canonicalize(right).map_err(StoreError::from)?)
}

fn existing_output_aliases_protected_file(project: &Path, output: &Path) -> Result<bool, ApiError> {
    if output.symlink_metadata().is_err() {
        return Ok(false);
    }
    if same_filesystem_identity(output, &project.join("project.json"))? {
        return Ok(true);
    }
    for directory in [project.join("history"), project.join("sources")] {
        if aliases_file_under(output, &directory)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn aliases_file_under(output: &Path, directory: &Path) -> Result<bool, ApiError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(StoreError::from(error).into()),
    };
    for entry in entries {
        let entry = entry.map_err(StoreError::from)?;
        let path = entry.path();
        let metadata = path.symlink_metadata().map_err(StoreError::from)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            if aliases_file_under(output, &path)? {
                return Ok(true);
            }
        } else if metadata.is_file() && same_filesystem_identity(output, &path)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn encode_id(id: &str) -> String {
    id.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn project_ids(project: &Project) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for scene in &project.scenes {
        ids.insert(scene.id.clone());
        for shot in &scene.shots {
            ids.insert(shot.id.clone());
            for take in &shot.takes {
                ids.insert(take.id.clone());
                for panel in &take.panels {
                    ids.insert(panel.id.clone());
                    for layer in &panel.layers {
                        ids.insert(layer.id.clone());
                    }
                }
            }
        }
    }
    for cut in &project.cuts {
        ids.insert(cut.id.clone());
        for clip in &cut.clips {
            ids.insert(clip.id.clone());
        }
    }
    for sticky in &project.stickies {
        ids.insert(sticky.id.clone());
    }
    ids
}
fn created_ids(before: &BTreeSet<String>, after: &BTreeSet<String>) -> Map<String, Value> {
    after
        .difference(before)
        .filter_map(|id| {
            id.split_once('-')
                .map(|(kind, _)| (kind.to_owned(), Value::String(id.clone())))
        })
        .collect()
}
pub fn map_error(error: ApiError) -> Value {
    let (kind, message, hint, valid, issues) = match error {
        ApiError::MissingBaseVersion => (
            "validation",
            "a write requires --base-version".into(),
            "run `storyboard show PROJECT` and copy its `version` value".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Authorship { message } => (
            "authorship",
            message,
            "create stickies with the active author only".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Usage { message } => (
            "usage",
            message,
            "run `storyboard <verb> --help` for usage".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Validation { message, valid } => (
            "validation",
            message,
            "correct the command and try again".into(),
            valid,
            Vec::new(),
        ),
        ApiError::Op(error) => (
            "validation",
            error.message,
            "correct the named field and try again".into(),
            error.valid,
            issue_values(error.issues),
        ),
        ApiError::Store(StoreError::Invalid(issues)) => (
            "validation",
            "project validation failed".into(),
            "correct every reported field".into(),
            Vec::new(),
            validation_values(issues),
        ),
        ApiError::Store(error) => (
            "store",
            error.to_string(),
            "check the project folder and retry".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Commit(CommitError::EmptyCommit) => (
            "empty_commit",
            "empty commit".into(),
            "supply at least one operation".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Commit(CommitError::Op(error)) => (
            "validation",
            error.message,
            "correct the named field and try again".into(),
            error.valid,
            issue_values(error.issues),
        ),
        ApiError::Commit(CommitError::Store(StoreError::Invalid(issues))) => (
            "validation",
            "project validation failed".into(),
            "correct every reported field".into(),
            Vec::new(),
            validation_values(issues),
        ),
        ApiError::Commit(CommitError::Conflict {
            current_version,
            reason,
            intervening,
        }) => {
            let no_undo = reason == "not enough commits by this author to undo";
            (
                if no_undo { "not_found" } else { "conflict" },
                reason,
                if no_undo {
                    "use storyboard history to find a commit by this author".into()
                } else {
                    "read the current version and retry the edit".into()
                },
                Vec::new(),
                vec![json!({"current_version": current_version, "intervening": intervening})],
            )
        }
        ApiError::Commit(error) => (
            "commit",
            error.to_string(),
            "check the project and retry".into(),
            Vec::new(),
            Vec::new(),
        ),
        ApiError::Render(error) => ("render", error.message, error.hint, error.valid, Vec::new()),
        ApiError::Compile(error) => (
            "compile",
            error.to_string(),
            "correct the sequence references and try again".into(),
            Vec::new(),
            Vec::new(),
        ),
    };
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), Value::String(kind.into()));
    body.insert("message".into(), Value::String(message));
    body.insert("hint".into(), Value::String(hint));
    body.insert("valid".into(), json!(valid));
    if !issues.is_empty() {
        body.insert("issues".into(), Value::Array(issues));
    }
    json!({"error": Value::Object(body)})
}
fn validation_values(issues: Vec<ValidationIssue>) -> Vec<Value> {
    issues
        .into_iter()
        .map(|issue| json!({"field": issue.field, "message": issue.message, "valid": issue.valid}))
        .collect()
}
fn issue_values(issues: Vec<storyboard_core::OpIssue>) -> Vec<Value> {
    issues
        .into_iter()
        .map(|issue| json!({"field": issue.field, "message": issue.message, "valid": issue.valid}))
        .collect()
}
