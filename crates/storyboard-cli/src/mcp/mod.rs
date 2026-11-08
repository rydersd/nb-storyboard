//! The stdio MCP surface is intentionally only a transport over `ops_api`.

use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use storyboard_core::{Author, ClipSource, CutSource, Op, ShotSource};
use storyboard_store::{history, import_source, open, scan_sources};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    args::{CutSheetArgs, PanelImageArgs},
    ops_api::{self, ApiError},
};

const AGREEMENT: &str = "Read with show, notes, history, and schema before changing a project. Writes use the base_version returned by a read or write; send small edits and then read the result. Stickies are the shared note channel: use note, reply, and resolve; an agent can only create stickies under its own client identity.";
const TOOLS: [(&str, &str); 30] = [
    ("new", "Create an empty storyboard project."),
    ("add_scene", "Add a scene to a project."),
    ("add_shot", "Add a shot with its first take and panel."),
    ("add_panel", "Add a panel to a take."),
    ("add_text", "Add a text layer to a panel."),
    ("add_image", "Add an image layer to a panel."),
    ("import", "Copy a file into sources."),
    ("sources", "List scanned sources."),
    ("add_take", "Add a take to a shot."),
    ("add_cut", "Add an alternative cut."),
    ("update_cut", "Rename a cut."),
    ("remove_cut", "Remove a cut."),
    ("add_clip", "Add a shot or nested-cut clip."),
    ("update_clip", "Update a clip take."),
    ("remove_clip", "Remove a clip."),
    ("set_shot", "Update shot story fields."),
    ("move_shot", "Move a shot into a scene."),
    ("select_take", "Choose a shot take."),
    ("trim", "Set a clip trim or slot."),
    ("undo", "Undo this author's recent commits."),
    ("history", "Read project history."),
    ("show", "Read the active sequence."),
    ("panel_image", "Render one panel as an image."),
    ("cut_sheet", "Render a sequence contact sheet."),
    ("note", "Add a sticky note."),
    ("reply", "Reply to a sticky note."),
    ("resolve", "Resolve a sticky note."),
    ("notes", "List sticky notes."),
    ("schema", "Read public operation and layer schemas."),
    ("apply", "Apply public operations when no named tool fits."),
];

pub fn run(workspace: &Path) -> Result<(), ApiError> {
    let workspace = workspace
        .canonicalize()
        .map_err(|e| ApiError::Store(e.into()))?;
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    let mut author = String::from("agent");
    for line in stdin.lock().lines() {
        let request: Value = match line.map(|line| serde_json::from_str(&line).ok()) {
            Ok(Some(request)) => request,
            _ => continue,
        };
        let id = request.get("id").cloned();
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        let result = match method {
            "initialize" => {
                author = params
                    .pointer("/clientInfo/name")
                    .and_then(Value::as_str)
                    .map(str::to_lowercase)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "agent".into());
                Ok(
                    json!({"protocolVersion":"2025-06-18", "capabilities":{"tools":{"listChanged":false}}, "serverInfo":{"name":"storyboard","version":env!("CARGO_PKG_VERSION")}, "instructions":AGREEMENT}),
                )
            }
            "tools/list" => Ok(
                json!({"tools": TOOLS.into_iter().map(|(name, description)| json!({"name":name,"description":description,"inputSchema":{"type":"object","additionalProperties":true}})).collect::<Vec<_>>() }),
            ),
            "tools/call" => call(&workspace, &author, params),
            _ => Err(ops_api::validation(format!("unknown MCP method {method}"))),
        };
        if let Some(id) = id {
            let response = match result {
                Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                Err(error) => json!({"jsonrpc":"2.0","id":id,"result":error_result(error)}),
            };
            serde_json::to_writer(&mut stdout, &response)
                .map_err(|e| ops_api::validation(e.to_string()))?;
            writeln!(stdout).map_err(|e| ApiError::Store(e.into()))?;
            stdout.flush().map_err(|e| ApiError::Store(e.into()))?;
        }
    }
    Ok(())
}

fn call(workspace: &Path, author: &str, params: Value) -> Result<Value, ApiError> {
    let name = required_value(&params, "name")?;
    let input = params
        .get("arguments")
        .and_then(Value::as_object)
        .ok_or_else(|| ops_api::validation("tool arguments must be an object"))?;
    match dispatch(workspace, author, name, input)? {
        Output::Text(value) => Ok(text(value, false)),
        Output::Image(value, bytes) => Ok(
            json!({"content":[{"type":"image","data":STANDARD.encode(bytes),"mimeType":"image/png"},{"type":"text","text":value.to_string()}]}),
        ),
    }
}

fn error_result(error: ApiError) -> Value {
    json!({"content":[{"type":"text","text":ops_api::map_error(error).to_string()}],"isError":true})
}
fn text(value: Value, is_error: bool) -> Value {
    json!({"content":[{"type":"text","text":value.to_string()}],"isError":is_error})
}
enum Output {
    Text(Value),
    Image(Value, Vec<u8>),
}

fn dispatch(
    workspace: &Path,
    client: &str,
    name: &str,
    input: &Map<String, Value>,
) -> Result<Output, ApiError> {
    let result = match name {
        "new" => {
            let dir = project_destination(workspace, path(input, "project")?)?;
            ops_api::create_project(
                &dir,
                required(input, "title")?,
                number(input, "fps", 24)?,
                number(input, "width", 1440)?,
                number(input, "height", 900)?,
            )
        }
        "add_scene" => write(
            workspace,
            input,
            client,
            Op::AddScene {
                id: opt(input, "id"),
                title: required(input, "title")?.into(),
                index: opt_num(input, "index")?,
            },
        ),
        "add_shot" => write(
            workspace,
            input,
            client,
            Op::AddShot {
                scene: required(input, "scene")?.into(),
                id: opt(input, "id"),
                title: required(input, "title")?.into(),
                index: opt_num(input, "index")?,
            },
        ),
        "add_panel" => add_panel(workspace, input, client),
        "add_text" => add_layer(workspace, input, client, "text"),
        "add_image" => add_layer(workspace, input, client, "image"),
        "import" => {
            let dir = project(workspace, input)?;
            Ok(
                json!({"path":import_source(&dir,&path(input,"source")?,&PathBuf::from("sources").join(path(input,"destination")?))?}),
            )
        }
        "sources" => Ok(json!({"sources":scan_sources(&project(workspace,input)?)?})),
        "add_take" => write(
            workspace,
            input,
            client,
            Op::AddTake {
                shot: required(input, "shot")?.into(),
                id: opt(input, "id"),
                name: required(input, "name")?.into(),
                index: opt_num(input, "index")?,
            },
        ),
        "add_cut" => write(
            workspace,
            input,
            client,
            Op::AddCut {
                id: opt(input, "id"),
                name: required(input, "name")?.into(),
                index: opt_num(input, "index")?,
            },
        ),
        "update_cut" => write(
            workspace,
            input,
            client,
            Op::UpdateCut {
                cut: required(input, "cut")?.into(),
                patch: fields([("name", Value::String(required(input, "name")?.into()))]),
            },
        ),
        "remove_cut" => write(
            workspace,
            input,
            client,
            Op::RemoveCut {
                cut: required(input, "cut")?.into(),
            },
        ),
        "add_clip" => add_clip(workspace, input, client),
        "update_clip" => update_clip(workspace, input, client),
        "remove_clip" => write(
            workspace,
            input,
            client,
            Op::RemoveClip {
                cut: required(input, "cut")?.into(),
                clip: required(input, "clip")?.into(),
            },
        ),
        "set_shot" => set_shot(workspace, input, client),
        "move_shot" => write(
            workspace,
            input,
            client,
            Op::MoveShotBetweenScenes {
                shot: required(input, "shot")?.into(),
                scene: required(input, "scene")?.into(),
                index: req_num(input, "index")?,
            },
        ),
        "select_take" => write(
            workspace,
            input,
            client,
            Op::SelectTake {
                shot: required(input, "shot")?.into(),
                take: required(input, "take")?.into(),
            },
        ),
        "trim" => trim(workspace, input, client),
        "undo" => {
            let dir = project(workspace, input)?;
            ops_api::undo_ops(
                &dir,
                required(input, "base_version")?,
                agent(client)?,
                number(input, "steps", 1)?,
            )
        }
        "history" => history_result(
            &project(workspace, input)?,
            number(input, "limit", 20)?,
            boolean(input, "full", false)?,
        ),
        "show" => ops_api::show(&project(workspace, input)?, opt_ref(input, "cut")),
        "panel_image" => {
            return render_panel(workspace, input)
                .map(|(value, bytes)| Output::Image(value, bytes));
        }
        "cut_sheet" => ops_api::cut_sheet(CutSheetArgs {
            dir: project(workspace, input)?,
            cut: opt(input, "cut"),
            width: number(input, "width", 1200)?,
            out: path(input, "out")?,
        }),
        "note" => write(
            workspace,
            input,
            client,
            Op::AddSticky {
                id: None,
                text: required(input, "text")?.into(),
                kind: opt(input, "kind").unwrap_or_else(|| "note".into()),
                author: agent(client)?,
                pin: ops_api::parse_pin(opt_ref(input, "pin").unwrap_or("none"))?,
                created: now()?,
            },
        ),
        "reply" => write(
            workspace,
            input,
            client,
            Op::ReplySticky {
                sticky: required(input, "sticky")?.into(),
                id: None,
                text: required(input, "text")?.into(),
                kind: opt(input, "kind").unwrap_or_else(|| "note".into()),
                author: agent(client)?,
                created: now()?,
            },
        ),
        "resolve" => write(
            workspace,
            input,
            client,
            Op::ResolveSticky {
                sticky: required(input, "sticky")?.into(),
            },
        ),
        "notes" => notes(workspace, input),
        "schema" => ops_api::schema(opt_ref(input, "op")),
        "apply" => {
            let ops = serde_json::from_value(
                input
                    .get("ops")
                    .cloned()
                    .ok_or_else(|| ops_api::validation("missing ops"))?,
            )
            .map_err(|e| ops_api::validation(e.to_string()))?;
            ops_api::commit_ops(
                &project(workspace, input)?,
                required(input, "base_version")?,
                ops,
                agent(client)?,
                opt(input, "note"),
            )
        }
        _ => return Err(ops_api::validation(format!("unknown tool {name}"))),
    }?;
    Ok(Output::Text(result))
}

fn write(
    workspace: &Path,
    input: &Map<String, Value>,
    client: &str,
    op: Op,
) -> Result<Value, ApiError> {
    ops_api::commit_ops(
        &project(workspace, input)?,
        required(input, "base_version")?,
        vec![op],
        agent(client)?,
        opt(input, "note"),
    )
}
fn add_panel(
    workspace: &Path,
    input: &Map<String, Value>,
    client: &str,
) -> Result<Value, ApiError> {
    let dir = project(workspace, input)?;
    let loaded = open(&dir)?;
    let (shot, take, _) = ops_api::target(
        &loaded.project,
        opt(input, "shot"),
        opt(input, "take"),
        None,
        opt_ref(input, "at"),
    )?;
    ops_api::commit_ops(
        &dir,
        required(input, "base_version")?,
        vec![Op::AddPanel {
            shot,
            take,
            id: opt(input, "id"),
            time: opt_num(input, "time")?,
            index: opt_num(input, "index")?,
        }],
        agent(client)?,
        opt(input, "note"),
    )
}
fn add_layer(
    workspace: &Path,
    input: &Map<String, Value>,
    client: &str,
    kind: &str,
) -> Result<Value, ApiError> {
    let dir = project(workspace, input)?;
    let loaded = open(&dir)?;
    let (shot, take, panel) = ops_api::target(
        &loaded.project,
        opt(input, "shot"),
        opt(input, "take"),
        opt(input, "panel"),
        opt_ref(input, "at"),
    )?;
    let fields = if kind == "text" {
        fields([
            ("text", Value::String(required(input, "text")?.into())),
            ("x", json!(number(input, "x", 0.0)?)),
            ("y", json!(number(input, "y", 0.0)?)),
            ("width", json!(number(input, "width", 400.0)?)),
            ("height", json!(number(input, "height", 100.0)?)),
            ("font_size", json!(number(input, "font_size", 32.0)?)),
            (
                "color",
                Value::String(opt(input, "color").unwrap_or_else(|| "#000000".into())),
            ),
        ])
    } else {
        fields([
            ("src", Value::String(source(required(input, "src")?)?)),
            ("x", json!(number(input, "x", 0.0)?)),
            ("y", json!(number(input, "y", 0.0)?)),
            ("width", json!(number(input, "width", 400.0)?)),
            ("height", json!(number(input, "height", 300.0)?)),
            (
                "fit",
                Value::String(opt(input, "fit").unwrap_or_else(|| "contain".into())),
            ),
        ])
    };
    ops_api::commit_ops(
        &dir,
        required(input, "base_version")?,
        vec![Op::AddLayer {
            shot,
            take,
            panel,
            id: None,
            layer_type: kind.into(),
            fields,
            index: None,
        }],
        agent(client)?,
        opt(input, "note"),
    )
}
fn add_clip(workspace: &Path, input: &Map<String, Value>, client: &str) -> Result<Value, ApiError> {
    let source = match (
        opt(input, "shot"),
        opt(input, "take"),
        opt(input, "nested_cut"),
    ) {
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
                "provide shot with optional take, or nested_cut",
            ));
        }
    };
    write(
        workspace,
        input,
        client,
        Op::AddClip {
            cut: required(input, "cut")?.into(),
            id: opt(input, "id"),
            source,
            index: opt_num(input, "index")?,
        },
    )
}
fn update_clip(
    workspace: &Path,
    input: &Map<String, Value>,
    client: &str,
) -> Result<Value, ApiError> {
    let dir = project(workspace, input)?;
    let loaded = open(&dir)?;
    let cut = required(input, "cut")?;
    let clip = required(input, "clip")?;
    let shot = loaded
        .project
        .cuts
        .iter()
        .find(|c| c.id == cut)
        .and_then(|c| c.clips.iter().find(|c| c.id == clip))
        .and_then(|c| match &c.source {
            ClipSource::Shot(s) => Some(s.shot.clone()),
            ClipSource::Cut(_) => None,
        })
        .ok_or_else(|| ops_api::validation("take can only update a shot clip"))?;
    ops_api::commit_ops(
        &dir,
        required(input, "base_version")?,
        vec![Op::UpdateClip {
            cut: cut.into(),
            clip: clip.into(),
            patch: fields([(
                "source",
                json!({"shot":{"shot":shot,"take":required(input,"take")?}}),
            )]),
        }],
        agent(client)?,
        opt(input, "note"),
    )
}
fn set_shot(workspace: &Path, input: &Map<String, Value>, client: &str) -> Result<Value, ApiError> {
    let mut patch = Map::new();
    for field in [
        "title", "action", "dialogue", "speaker", "camera", "notes", "duration",
    ] {
        if let Some(value) = input.get(field) {
            patch.insert(field.into(), value.clone());
        }
    }
    if patch.is_empty() {
        return Err(ops_api::validation("set_shot requires at least one field"));
    }
    write(
        workspace,
        input,
        client,
        Op::UpdateShot {
            shot: required(input, "shot")?.into(),
            patch,
        },
    )
}
fn trim(workspace: &Path, input: &Map<String, Value>, client: &str) -> Result<Value, ApiError> {
    let mut patch = Map::new();
    for field in ["in", "out", "slot"] {
        if let Some(value) = input.get(field) {
            patch.insert(field.into(), value.clone());
        }
    }
    if patch.is_empty() {
        return Err(ops_api::validation("trim requires in, out, or slot"));
    }
    write(
        workspace,
        input,
        client,
        Op::UpdateClip {
            cut: required(input, "cut")?.into(),
            clip: required(input, "clip")?.into(),
            patch,
        },
    )
}
fn render_panel(
    workspace: &Path,
    input: &Map<String, Value>,
) -> Result<(Value, Vec<u8>), ApiError> {
    let value = ops_api::panel_image(PanelImageArgs {
        dir: project(workspace, input)?,
        shot: opt(input, "shot"),
        take: opt(input, "take"),
        panel: opt(input, "panel"),
        at: opt(input, "at"),
        width: number(input, "width", 960)?,
        mode: opt(input, "mode").unwrap_or_else(|| "stage".into()),
        out: opt(input, "out").map(PathBuf::from),
    })?;
    let path = value
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| ops_api::validation("render returned no path"))?;
    let bytes = fs::read(path).map_err(storyboard_store::StoreError::from)?;
    Ok((value, bytes))
}
fn history_result(dir: &Path, limit: usize, full: bool) -> Result<Value, ApiError> {
    let records = history(dir, limit)?;
    if full {
        Ok(json!({"history":records}))
    } else {
        Ok(
            json!({"history":records.iter().map(storyboard_store::CommitSummary::from).collect::<Vec<_>>()}),
        )
    }
}
fn notes(workspace: &Path, input: &Map<String, Value>) -> Result<Value, ApiError> {
    let loaded = open(&project(workspace, input)?)?;
    let kind = opt_ref(input, "kind");
    if let Some(kind) = kind
        && !["note", "todo", "question"].contains(&kind)
    {
        return Err(ops_api::options(
            "kind must be note, todo, or question",
            ["note", "todo", "question"],
        ));
    }
    let author = opt(input, "author")
        .map(|a| ops_api::author(Some(a)))
        .transpose()?;
    let pin = opt_ref(input, "pin").map(ops_api::parse_pin).transpose()?;
    let resolved = boolean(input, "resolved", false)?;
    let unresolved = boolean(input, "unresolved", false)?;
    if resolved && unresolved {
        return Err(ops_api::validation("resolved conflicts with unresolved"));
    }
    let notes: Vec<_> = loaded
        .project
        .stickies
        .into_iter()
        .filter(|s| s.reply_to.is_none())
        .filter(|s| kind.is_none_or(|k| s.kind == k))
        .filter(|s| author.as_ref().is_none_or(|a| s.author == *a))
        .filter(|s| pin.as_ref().is_none_or(|p| s.pin == *p))
        .filter(|s| !resolved || s.resolved)
        .filter(|s| !unresolved || !s.resolved)
        .collect();
    Ok(json!({"version":loaded.version,"notes":notes}))
}
fn project(workspace: &Path, input: &Map<String, Value>) -> Result<PathBuf, ApiError> {
    let requested = path(input, "project")?;
    let path = if requested.is_absolute() {
        requested
    } else {
        workspace.join(requested)
    };
    let path = path.canonicalize().map_err(|e| ApiError::Store(e.into()))?;
    if path.starts_with(workspace) {
        Ok(path)
    } else {
        Err(ops_api::validation(
            "project must be inside the MCP workspace",
        ))
    }
}
fn project_destination(workspace: &Path, requested: PathBuf) -> Result<PathBuf, ApiError> {
    let path = if requested.is_absolute() {
        requested
    } else {
        workspace.join(requested)
    };
    if path.starts_with(workspace) {
        Ok(path)
    } else {
        Err(ops_api::validation(
            "project must be inside the MCP workspace",
        ))
    }
}
fn agent(name: &str) -> Result<Author, ApiError> {
    ops_api::author(Some(format!("agent:{name}")))
}
fn now() -> Result<String, ApiError> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|e| ops_api::validation(e.to_string()))
}
fn source(src: &str) -> Result<String, ApiError> {
    let src = src.strip_prefix("sources/").unwrap_or(src);
    if src.is_empty() {
        Err(ops_api::validation("src must name a source"))
    } else {
        Ok(format!("sources/{src}"))
    }
}
fn fields<const N: usize>(values: [(&str, Value); N]) -> Map<String, Value> {
    values.into_iter().map(|(k, v)| (k.into(), v)).collect()
}
fn required<'a>(input: &'a Map<String, Value>, name: &str) -> Result<&'a str, ApiError> {
    input
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ops_api::validation(format!("missing or invalid {name}")))
}
fn required_value<'a>(input: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    input
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ops_api::validation(format!("missing or invalid {name}")))
}
fn opt(input: &Map<String, Value>, name: &str) -> Option<String> {
    input.get(name).and_then(Value::as_str).map(str::to_owned)
}
fn opt_ref<'a>(input: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    input.get(name).and_then(Value::as_str)
}
fn path(input: &Map<String, Value>, name: &str) -> Result<PathBuf, ApiError> {
    Ok(PathBuf::from(required(input, name)?))
}
fn number<T: serde::de::DeserializeOwned>(
    input: &Map<String, Value>,
    name: &str,
    default: T,
) -> Result<T, ApiError> {
    input
        .get(name)
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|e| ops_api::validation(format!("invalid {name}: {e}")))
        })
        .transpose()
        .map(|v| v.unwrap_or(default))
}
fn req_num<T: serde::de::DeserializeOwned>(
    input: &Map<String, Value>,
    name: &str,
) -> Result<T, ApiError> {
    input
        .get(name)
        .cloned()
        .ok_or_else(|| ops_api::validation(format!("missing {name}")))
        .and_then(|v| {
            serde_json::from_value(v)
                .map_err(|e| ops_api::validation(format!("invalid {name}: {e}")))
        })
}
fn opt_num<T: serde::de::DeserializeOwned>(
    input: &Map<String, Value>,
    name: &str,
) -> Result<Option<T>, ApiError> {
    input
        .get(name)
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|e| ops_api::validation(format!("invalid {name}: {e}")))
        })
        .transpose()
}
fn boolean(input: &Map<String, Value>, name: &str, default: bool) -> Result<bool, ApiError> {
    number(input, name, default)
}
