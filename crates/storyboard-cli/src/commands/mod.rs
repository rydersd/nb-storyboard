use serde_json::{Value, json};
use storyboard_core::{ClipSource, CutSource, Op, ShotSource};
use storyboard_store::{import_source, index, open_workspace, scan_sources};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    args::*,
    movie_export, movie_import,
    ops_api::{self, ApiError},
    sequence_import,
};

pub fn run(command: Command) -> Result<Value, ApiError> {
    match command {
        Command::Mcp(_) => Err(ops_api::validation(
            "MCP must run through the stdio entry point",
        )),
        Command::Serve(_) => Err(ops_api::validation(
            "serve must run through its own entry point",
        )),
        Command::ExportMovie(a) => movie_export::export(
            &a.dir,
            a.cut.as_deref(),
            movie_export::ImageMode::parse(&a.mode)?,
        ),
        Command::New(a) => ops_api::create_project(&a.dir, &a.title, a.fps, a.width, a.height),
        Command::Index(a) => workspace_index(&a.workspace),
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
        Command::ImportShot(a) => {
            let author = ops_api::author(a.write.author.clone())?;
            let loaded = storyboard_store::open(&a.write.dir)?;
            let mut files: Vec<_> = a
                .images
                .iter()
                .map(|path| {
                    let name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("")
                        .to_owned();
                    (name, path.clone())
                })
                .collect();
            sequence_import::sort_images(&mut files)?;
            // Validate the whole document batch before copying source material.
            let planned: Vec<_> = files
                .iter()
                .map(|(name, _)| {
                    (
                        name.clone(),
                        format!("sources/imported-shots/preview/{name}"),
                    )
                })
                .collect();
            sequence_import::import_ops(
                &loaded.project,
                &a.scene,
                &a.title,
                a.duration,
                a.index,
                &planned,
            )?;
            let folder = format!(
                "seq-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|error| ops_api::validation(error.to_string()))?
                    .as_nanos()
            );
            let mut imported = Vec::new();
            for (name, source) in files {
                let destination = std::path::PathBuf::from("sources/imported-shots")
                    .join(&folder)
                    .join(&name);
                let relative = import_source(&a.write.dir, &source, &destination)?;
                imported.push((name, relative.to_string_lossy().replace('\\', "/")));
            }
            let ops = sequence_import::import_ops(
                &loaded.project,
                &a.scene,
                &a.title,
                a.duration,
                a.index,
                &imported,
            )?;
            ops_api::commit_ops(
                &a.write.dir,
                &a.write.base_version,
                ops,
                author,
                a.write.note,
            )
        }
        Command::RemoveScene(a) => write(&a.write, ops_api::remove_scene_op(a.scene)),
        Command::RemoveShot(a) => write(&a.write, ops_api::remove_shot_op(a.shot)),
        Command::AddPanel(a) => {
            let op = ops_api::add_panel_op(
                &a.write.dir,
                a.shot,
                a.take,
                a.at.as_deref(),
                a.id,
                a.time,
                a.index,
            )?;
            write(&a.write, op)
        }
        Command::RemovePanel(a) => {
            let op =
                ops_api::remove_panel_op(&a.write.dir, a.shot, a.take, a.panel, a.at.as_deref())?;
            write(&a.write, op)
        }
        Command::AddText(a) => {
            let op = ops_api::add_text_op(
                &a.write.dir,
                a.shot,
                a.take,
                a.panel,
                a.at.as_deref(),
                a.text,
                a.x,
                a.y,
                a.width,
                a.height,
                a.font_size,
                a.color,
            )?;
            write(&a.write, op)
        }
        Command::AddImage(a) => {
            let op = ops_api::add_image_op(
                &a.write.dir,
                a.shot,
                a.take,
                a.panel,
                a.at.as_deref(),
                &a.src,
                a.x,
                a.y,
                a.width,
                a.height,
                a.fit,
            )?;
            write(&a.write, op)
        }
        Command::RemoveLayer(a) => {
            let op = ops_api::remove_layer_op(
                &a.write.dir,
                a.shot,
                a.take,
                a.panel,
                a.at.as_deref(),
                a.layer,
            )?;
            write(&a.write, op)
        }
        Command::Import(a) => Ok(
            json!({"path": import_source(&a.dir, &a.source, &std::path::PathBuf::from("sources").join(a.destination))?}),
        ),
        Command::Sources(a) => ops_api::sources_result(&a.dir),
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
                patch: [("name".into(), json!(a.name))].into_iter().collect(),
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
            let op = ops_api::update_clip_take_op(&a.write.dir, a.cut, a.clip, a.take)?;
            write(&a.write, op)
        }
        Command::RemoveClip(a) => write(
            &a.write,
            Op::RemoveClip {
                cut: a.cut,
                clip: a.clip,
            },
        ),
        Command::ReorderClip(a) => {
            write(&a.write, ops_api::reorder_clip_op(a.cut, a.clip, a.index))
        }
        Command::SetActiveCut(a) => {
            let op = ops_api::set_active_cut_op(a.cut, a.story)?;
            write(&a.write, op)
        }
        Command::SetShot(a) => {
            let op = ops_api::set_shot_op(
                a.shot, a.title, a.action, a.dialogue, a.speaker, a.camera, a.notes, a.duration,
            )?;
            write(&a.write, op)
        }
        Command::ReplaceMovie(a) => movie_import::replace_movie(
            &a.write.dir,
            &a.write.base_version,
            &a.shot,
            &a.source,
            ops_api::author(a.write.author)?,
            a.write.note,
        ),
        Command::MoveShotToScene(a) => write(
            &a.write,
            ops_api::move_shot_to_scene_op(a.shot, a.scene, a.index),
        ),
        Command::ReorderShot(a) => write(&a.write, ops_api::reorder_shot_op(a.shot, a.index)),
        Command::AddRef(a) => ops_api::commit_add_ref(
            &a.write.dir,
            &a.write.base_version,
            a.shot,
            a.take,
            &a.reference,
            ops_api::author(a.write.author)?,
            a.write.note,
        ),
        Command::RemoveRef(a) => {
            let op = ops_api::ref_op(a.shot, a.take, &a.reference, false)?;
            write(&a.write, op)
        }
        Command::SelectTake(a) => write(
            &a.write,
            Op::SelectTake {
                shot: a.shot,
                take: a.take,
            },
        ),
        Command::Trim(a) => {
            let op = ops_api::trim_op(a.cut, a.clip, a.r#in, a.out, a.slot)?;
            write(&a.write, op)
        }
        Command::Undo(a) => ops_api::undo_ops(
            &a.write.dir,
            &a.write.base_version,
            ops_api::author(a.write.author)?,
            a.steps,
        ),
        Command::Redo(a) => ops_api::redo_ops(
            &a.write.dir,
            &a.write.base_version,
            ops_api::author(a.write.author)?,
            a.steps,
        ),
        Command::History(a) => ops_api::history_result(&a.dir, a.limit, a.full),
        Command::Show(a) => ops_api::show(&a.dir, a.cut.as_deref()),
        Command::Describe(a) => ops_api::describe(&a.dir, a.shot, a.take, a.panel, a.at.as_deref()),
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
        Command::Notes(a) => ops_api::notes_result(
            &a.dir,
            a.kind,
            a.author,
            a.pin,
            a.resolved,
            a.unresolved,
            a.all,
        ),
        Command::Schema(a) => ops_api::schema(a.op.as_deref()),
    }
}

pub(crate) fn workspace_index(root: &std::path::Path) -> Result<Value, ApiError> {
    Ok(json!({"projects": index(&open_workspace(root)?)?}))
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

fn now() -> Result<String, ApiError> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| ops_api::validation(error.to_string()))
}
