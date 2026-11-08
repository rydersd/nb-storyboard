use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};
use storyboard_core::{
    Op, Pin, RenderMode, compile_active, compile_cut, render_cut_sheet, render_panel,
};
use storyboard_store::{StoreError, history, import_source, open, scan_sources};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    args::*,
    ops_api::{self, ApiError},
};

pub fn run(command: Command) -> Result<Value, ApiError> {
    match command {
        Command::New(a) => ops_api::create_project(&a.dir, &a.title, a.fps, a.width, a.height),
        Command::AddScene(a) => write(
            &a.write,
            Op::AddScene {
                id: a.id,
                title: a.title,
                index: a.index,
            },
        ),
        Command::AddShot(a) => write(
            &a.write,
            Op::AddShot {
                scene: a.scene,
                id: a.id,
                title: a.title,
                index: a.index,
            },
        ),
        Command::AddPanel(a) => write(
            &a.write,
            Op::AddPanel {
                shot: a.shot,
                take: a.take,
                id: a.id,
                time: a.time,
                index: a.index,
            },
        ),
        Command::AddText(a) => add_layer(
            a.write,
            a.shot,
            a.take,
            a.panel,
            a.at,
            "text",
            fields([
                ("text", json!(a.text)),
                ("x", json!(a.x)),
                ("y", json!(a.y)),
                ("width", json!(a.width)),
                ("height", json!(a.height)),
                ("font_size", json!(a.font_size)),
                ("color", json!(a.color)),
            ]),
        ),
        Command::AddImage(a) => add_layer(
            a.write,
            a.shot,
            a.take,
            a.panel,
            a.at,
            "image",
            fields([
                ("src", json!(a.src)),
                ("x", json!(a.x)),
                ("y", json!(a.y)),
                ("width", json!(a.width)),
                ("height", json!(a.height)),
                ("fit", json!(a.fit)),
            ]),
        ),
        Command::Import(a) => Ok(
            json!({"path": import_source(&a.dir, &a.source, &PathBuf::from("sources").join(a.destination))?}),
        ),
        Command::Sources { dir } => Ok(json!({"sources": scan_sources(&dir)?})),
        Command::MoveShot(a) => write(
            &a.write,
            Op::MoveShotBetweenScenes {
                shot: a.shot,
                scene: a.scene,
                index: a.index,
            },
        ),
        Command::SelectTake(a) => write(
            &a.write,
            Op::SelectTake {
                shot: a.shot,
                take: a.take,
            },
        ),
        Command::Trim(a) => {
            if a.r#in.is_none() && a.out.is_none() && a.slot.is_none() {
                return Err(ops_api::validation("trim requires --in, --out, or --slot"));
            }
            let mut patch = Map::new();
            if let Some(value) = a.r#in {
                patch.insert("in".into(), json!(value));
            }
            if let Some(value) = a.out {
                patch.insert("out".into(), json!(value));
            }
            if let Some(value) = a.slot {
                patch.insert("slot".into(), json!(value));
            }
            write(
                &a.write,
                Op::UpdateClip {
                    cut: a.cut,
                    clip: a.clip,
                    patch,
                },
            )
        }
        Command::Undo(a) => ops_api::undo_ops(
            &a.write.dir,
            &a.write.base_version,
            ops_api::author(a.write.author)?,
            a.steps,
        ),
        Command::History(a) => history_result(&a.dir, a.limit, a.full),
        Command::Show(a) => show(&a.dir, a.cut.as_deref()),
        Command::PanelImage(a) => panel_image(a),
        Command::CutSheet(a) => cut_sheet(a),
        Command::Note(a) => write(
            &a.write,
            Op::AddSticky {
                id: None,
                text: a.text,
                kind: a.kind,
                author: ops_api::author(a.write.author.clone())?,
                pin: parse_pin(&a.pin)?,
                created: now()?,
            },
        ),
        Command::Reply(a) => write(
            &a.write,
            Op::ReplySticky {
                sticky: a.sticky,
                id: None,
                text: a.text,
                kind: a.kind,
                author: ops_api::author(a.write.author.clone())?,
                created: now()?,
            },
        ),
        Command::Resolve(a) => write(&a.write, Op::ResolveSticky { sticky: a.sticky }),
        Command::Notes(a) => notes(a),
        Command::Schema => Ok(schema()),
    }
}

fn write(write: &WriteArgs, op: Op) -> Result<Value, ApiError> {
    ops_api::commit_ops(
        &write.dir,
        &write.base_version,
        vec![op],
        ops_api::author(write.author.clone())?,
    )
}
fn add_layer(
    write_args: WriteArgs,
    shot: Option<String>,
    take: Option<String>,
    panel: Option<String>,
    at: Option<usize>,
    layer_type: &str,
    fields: Map<String, Value>,
) -> Result<Value, ApiError> {
    let loaded = open(&write_args.dir)?;
    let (shot, take, panel) = target(&loaded.project, shot, take, panel, at)?;
    write(
        &write_args,
        Op::AddLayer {
            shot,
            take,
            panel,
            id: None,
            layer_type: layer_type.into(),
            fields,
            index: None,
        },
    )
}
fn fields<const N: usize>(values: [(&str, Value); N]) -> Map<String, Value> {
    values
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect()
}
fn now() -> Result<String, ApiError> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| ops_api::validation(error.to_string()))
}
fn parse_pin(value: &str) -> Result<Pin, ApiError> {
    Pin::parse(value).map_err(ops_api::validation)
}

fn target(
    project: &storyboard_core::Project,
    shot: Option<String>,
    take: Option<String>,
    panel: Option<String>,
    at: Option<usize>,
) -> Result<(String, String, String), ApiError> {
    if let Some(position) = at {
        if shot.is_some() || take.is_some() || panel.is_some() {
            return Err(ops_api::validation(
                "--at cannot be combined with --shot, --take, or --panel",
            ));
        }
        let sequence = compile_active(project)?;
        let item = sequence
            .items
            .get(
                position
                    .checked_sub(1)
                    .ok_or_else(|| ops_api::validation("--at starts at 1"))?,
            )
            .ok_or_else(|| ops_api::validation("--at is beyond the active sequence"))?;
        let panel = project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .find(|candidate| candidate.id == item.shot)
            .and_then(|shot| {
                shot.takes
                    .iter()
                    .find(|candidate| candidate.id == item.take)
            })
            .and_then(|take| take.panels.first())
            .ok_or_else(|| ops_api::validation("selected sequence item has no panel"))?;
        return Ok((item.shot.clone(), item.take.clone(), panel.id.clone()));
    }
    match (shot, take, panel) {
        (Some(shot), Some(take), Some(panel)) => Ok((shot, take, panel)),
        _ => Err(ops_api::validation(
            "provide --shot, --take, and --panel, or provide --at",
        )),
    }
}

fn history_result(dir: &Path, limit: usize, full: bool) -> Result<Value, ApiError> {
    let records = history(dir, limit)?;
    if full {
        Ok(json!({"history": records}))
    } else {
        Ok(
            json!({"history": records.iter().map(storyboard_store::CommitSummary::from).collect::<Vec<_>>() }),
        )
    }
}
fn show(dir: &Path, cut: Option<&str>) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    let sequence = match cut {
        Some(cut) => compile_cut(&loaded.project, cut)?,
        None => compile_active(&loaded.project)?,
    };
    let shots: Vec<_> = sequence.items.iter().enumerate().map(|(index, item)| {
        let title = loaded.project.scenes.iter().flat_map(|scene| &scene.shots).find(|shot| shot.id == item.shot).map(|shot| shot.title.clone()).unwrap_or_default();
        json!({"position": index + 1, "start": item.start, "end": item.end, "shot": item.shot, "take": item.take, "title": title, "offset": item.offset, "clip": item.clip})
    }).collect();
    let warnings: Vec<_> = sequence
        .warnings
        .iter()
        .map(|warning| json!({"field": warning.field, "message": warning.message}))
        .collect();
    Ok(
        json!({"version": loaded.version, "frames": sequence.frames, "shots": shots, "warnings": warnings}),
    )
}
fn panel_image(args: PanelImageArgs) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let (shot, take, panel) = target(&loaded.project, args.shot, args.take, args.panel, args.at)?;
    let mode = match args.mode.as_str() {
        "stage" => RenderMode::Stage,
        "board" => RenderMode::Board,
        _ => {
            return Err(ops_api::options(
                "mode must be stage or board",
                ["stage", "board"],
            ));
        }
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
        args.dir
            .join(".cache")
            .join(format!("panel-{shot}-{take}-{panel}.png"))
    });
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(StoreError::from)?;
    }
    fs::write(&path, rendered.png).map_err(StoreError::from)?;
    Ok(
        json!({"path": path, "width": rendered.width, "height": rendered.height, "warnings": rendered.warnings}),
    )
}
fn cut_sheet(args: CutSheetArgs) -> Result<Value, ApiError> {
    let loaded = open(&args.dir)?;
    let sequence = match args.cut {
        Some(cut) => compile_cut(&loaded.project, &cut)?,
        None => compile_active(&loaded.project)?,
    };
    let rendered = render_cut_sheet(&loaded.project, &args.dir, &sequence, args.width)?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent).map_err(StoreError::from)?;
    }
    fs::write(&args.out, rendered.png).map_err(StoreError::from)?;
    Ok(
        json!({"path": args.out, "width": rendered.width, "height": rendered.height, "warnings": rendered.warnings}),
    )
}
fn notes(args: NotesArgs) -> Result<Value, ApiError> {
    if args.resolved && args.unresolved {
        return Err(ops_api::validation(
            "--resolved conflicts with --unresolved",
        ));
    }
    let loaded = open(&args.dir)?;
    let author = args
        .author
        .map(|value| ops_api::author(Some(value)))
        .transpose()?;
    let pin = args.pin.map(|value| parse_pin(&value)).transpose()?;
    let notes: Vec<_> = loaded
        .project
        .stickies
        .into_iter()
        .filter(|sticky| args.kind.as_deref().is_none_or(|kind| sticky.kind == kind))
        .filter(|sticky| {
            author
                .as_ref()
                .is_none_or(|author| sticky.author == *author)
        })
        .filter(|sticky| pin.as_ref().is_none_or(|pin| sticky.pin == *pin))
        .filter(|sticky| !args.resolved || sticky.resolved)
        .filter(|sticky| !args.unresolved || !sticky.resolved)
        .collect();
    Ok(json!({"version": loaded.version, "notes": notes}))
}
fn schema() -> Value {
    json!({
        "ops": ["add_scene", "remove_scene", "move_scene", "update_scene", "add_shot", "remove_shot", "move_shot", "update_shot", "add_take", "remove_take", "move_take", "update_take", "select_take", "duplicate_take", "add_panel", "remove_panel", "move_panel", "update_panel", "add_layer", "remove_layer", "move_layer", "update_layer", "add_sticky", "remove_sticky", "move_sticky", "update_sticky", "add_clip", "remove_clip", "reorder_clip", "update_clip", "add_cut", "remove_cut", "set_active_cut", "move_shot_between_scenes", "add_ref", "remove_ref", "resolve_sticky", "reply_sticky", "move_node"],
        "layers": {"image": {"required": ["src"], "fields": ["x", "y", "width", "height", "opacity", "hidden", "label", "src", "fit", "crop"]}, "text": {"required": ["text"], "fields": ["x", "y", "width", "height", "opacity", "hidden", "label", "text", "font_size", "weight", "align", "color"]}, "solid": {"fields": ["x", "y", "width", "height", "opacity", "hidden", "label", "fill"]}, "box": {"fields": ["x", "y", "width", "height", "opacity", "hidden", "label"]}}
    })
}
