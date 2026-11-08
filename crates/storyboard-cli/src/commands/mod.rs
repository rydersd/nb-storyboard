use std::path::Path;

use serde_json::{Map, Value, json};
use storyboard_core::{ClipSource, CutSource, Op, ShotSource};
use storyboard_store::{history, import_source, open, scan_sources};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    args::*,
    ops_api::{self, ApiError},
};

pub fn run(command: Command) -> Result<Value, ApiError> {
    match command {
        Command::Mcp(_) => Err(ops_api::validation(
            "MCP must run through the stdio entry point",
        )),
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
        Command::AddPanel(a) => add_panel(a),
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
                ("src", json!(normalize_source_path(&a.src)?)),
                ("x", json!(a.x)),
                ("y", json!(a.y)),
                ("width", json!(a.width)),
                ("height", json!(a.height)),
                ("fit", json!(a.fit)),
            ]),
        ),
        Command::Import(a) => Ok(
            json!({"path": import_source(&a.dir, &a.source, &std::path::PathBuf::from("sources").join(a.destination))?}),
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
        Command::AddTake(a) => write(
            &a.write,
            Op::AddTake {
                shot: a.shot,
                id: a.id,
                name: a.name,
                index: a.index,
            },
        ),
        Command::AddCut(a) => write(
            &a.write,
            Op::AddCut {
                id: a.id,
                name: a.name,
                index: a.index,
            },
        ),
        Command::UpdateCut(a) => write(
            &a.write,
            Op::UpdateCut {
                cut: a.cut,
                patch: fields([("name", json!(a.name))]),
            },
        ),
        Command::RemoveCut(a) => write(&a.write, Op::RemoveCut { cut: a.cut }),
        Command::AddClip(a) => {
            let source = match (a.shot, a.take, a.nested_cut) {
                (Some(shot), take, None) => ClipSource::Shot(ShotSource {
                    shot,
                    take,
                    extra: Default::default(),
                    source_extra: Default::default(),
                }),
                (None, None, Some(cut)) => ClipSource::Cut(CutSource {
                    cut,
                    extra: Default::default(),
                    source_extra: Default::default(),
                }),
                _ => {
                    return Err(ops_api::validation(
                        "provide --shot [--take] or --nested-cut",
                    ));
                }
            };
            write(
                &a.write,
                Op::AddClip {
                    cut: a.cut,
                    id: a.id,
                    source,
                    index: a.index,
                },
            )
        }
        Command::UpdateClip(a) => {
            let Some(take) = a.take else {
                return Err(ops_api::validation("update-clip requires --take"));
            };
            let loaded = open(&a.write.dir)?;
            let shot = loaded
                .project
                .cuts
                .iter()
                .find(|cut| cut.id == a.cut)
                .and_then(|cut| cut.clips.iter().find(|clip| clip.id == a.clip))
                .and_then(|clip| match &clip.source {
                    ClipSource::Shot(source) => Some(source.shot.clone()),
                    ClipSource::Cut(_) => None,
                })
                .ok_or_else(|| ops_api::validation("--take can only update a shot clip"))?;
            write(
                &a.write,
                Op::UpdateClip {
                    cut: a.cut,
                    clip: a.clip,
                    patch: fields([("source", json!({"shot": {"shot": shot, "take": take}}))]),
                },
            )
        }
        Command::RemoveClip(a) => write(
            &a.write,
            Op::RemoveClip {
                cut: a.cut,
                clip: a.clip,
            },
        ),
        Command::SetShot(a) => set_shot(a),
        Command::SelectTake(a) => write(
            &a.write,
            Op::SelectTake {
                shot: a.shot,
                take: a.take,
            },
        ),
        Command::Trim(a) => trim(a),
        Command::Undo(a) => ops_api::undo_ops(
            &a.write.dir,
            &a.write.base_version,
            ops_api::author(a.write.author)?,
            a.steps,
        ),
        Command::History(a) => history_result(&a.dir, a.limit, a.full),
        Command::Show(a) => ops_api::show(&a.dir, a.cut.as_deref()),
        Command::PanelImage(a) => ops_api::panel_image(a),
        Command::CutSheet(a) => ops_api::cut_sheet(a),
        Command::Note(a) => write(
            &a.write,
            Op::AddSticky {
                id: None,
                text: a.text,
                kind: a.kind,
                author: ops_api::author(a.write.author.clone())?,
                pin: ops_api::parse_pin(&a.pin)?,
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
        Command::Schema(a) => ops_api::schema(a.op.as_deref()),
    }
}

fn write(write: &WriteArgs, op: Op) -> Result<Value, ApiError> {
    ops_api::commit_ops(
        &write.dir,
        &write.base_version,
        vec![op],
        ops_api::author(write.author.clone())?,
        write.note.clone(),
    )
}

fn add_panel(args: AddPanelArgs) -> Result<Value, ApiError> {
    let (shot, take) = match (args.at.as_deref(), args.shot, args.take) {
        (Some(at), None, None) => {
            let loaded = open(&args.write.dir)?;
            let (shot, take, _) = ops_api::target(&loaded.project, None, None, None, Some(at))?;
            (shot, take)
        }
        (Some(_), _, _) => {
            return Err(ops_api::validation(
                "--at cannot be combined with --shot or --take",
            ));
        }
        (None, Some(shot), Some(take)) => (shot, take),
        (None, _, _) => {
            return Err(ops_api::validation(
                "provide --shot and --take, or provide --at",
            ));
        }
    };
    write(
        &args.write,
        Op::AddPanel {
            shot,
            take,
            id: args.id,
            time: args.time,
            index: args.index,
        },
    )
}

fn add_layer(
    write_args: WriteArgs,
    shot: Option<String>,
    take: Option<String>,
    panel: Option<String>,
    at: Option<String>,
    layer_type: &str,
    fields: Map<String, Value>,
) -> Result<Value, ApiError> {
    let loaded = open(&write_args.dir)?;
    let (shot, take, panel) = ops_api::target(&loaded.project, shot, take, panel, at.as_deref())?;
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

fn set_shot(args: SetShotArgs) -> Result<Value, ApiError> {
    let mut patch = Map::new();
    for (field, value) in [
        ("title", args.title.map(Value::String)),
        ("action", args.action.map(Value::String)),
        ("dialogue", args.dialogue.map(Value::String)),
        ("speaker", args.speaker.map(Value::String)),
        ("camera", args.camera.map(Value::String)),
        ("notes", args.notes.map(Value::String)),
        ("duration", args.duration.map(|value| json!(value))),
    ] {
        if let Some(value) = value {
            patch.insert(field.into(), value);
        }
    }
    if patch.is_empty() {
        return Err(ops_api::validation("set-shot requires at least one field"));
    }
    write(
        &args.write,
        Op::UpdateShot {
            shot: args.shot,
            patch,
        },
    )
}

fn trim(args: TrimArgs) -> Result<Value, ApiError> {
    if args.r#in.is_none() && args.out.is_none() && args.slot.is_none() {
        return Err(ops_api::validation("trim requires --in, --out, or --slot"));
    }
    let mut patch = Map::new();
    if let Some(value) = args.r#in {
        patch.insert("in".into(), json!(value));
    }
    if let Some(value) = args.out {
        patch.insert("out".into(), json!(value));
    }
    if let Some(value) = args.slot {
        patch.insert("slot".into(), json!(value));
    }
    write(
        &args.write,
        Op::UpdateClip {
            cut: args.cut,
            clip: args.clip,
            patch,
        },
    )
}

fn fields<const N: usize>(values: [(&str, Value); N]) -> Map<String, Value> {
    values
        .into_iter()
        .map(|(key, value)| (key.into(), value))
        .collect()
}

fn normalize_source_path(src: &str) -> Result<String, ApiError> {
    let stripped = src.strip_prefix("sources/").unwrap_or(src);
    if stripped.is_empty() {
        return Err(ops_api::validation("--src must name a file below sources/"));
    }
    Ok(format!("sources/{stripped}"))
}

fn now() -> Result<String, ApiError> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| ops_api::validation(error.to_string()))
}

fn history_result(dir: &Path, limit: usize, full: bool) -> Result<Value, ApiError> {
    let records = history(dir, limit)?;
    if full {
        Ok(json!({"history": records}))
    } else {
        Ok(
            json!({"history": records.iter().map(storyboard_store::CommitSummary::from).collect::<Vec<_>>()}),
        )
    }
}

fn notes(args: NotesArgs) -> Result<Value, ApiError> {
    if args.resolved && args.unresolved {
        return Err(ops_api::validation(
            "--resolved conflicts with --unresolved",
        ));
    }
    if let Some(kind) = args.kind.as_deref()
        && !["note", "todo", "question"].contains(&kind)
    {
        return Err(ops_api::options(
            "kind must be note, todo, or question",
            ["note", "todo", "question"],
        ));
    }
    let loaded = open(&args.dir)?;
    let author = args
        .author
        .map(|value| ops_api::author(Some(value)))
        .transpose()?;
    let pin = args
        .pin
        .map(|value| ops_api::parse_pin(&value))
        .transpose()?;
    let notes: Vec<_> = loaded
        .project
        .stickies
        .into_iter()
        .filter(|sticky| sticky.reply_to.is_none())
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
