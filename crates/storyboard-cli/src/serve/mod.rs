//! `storyboard serve`: the local workbench. A small synchronous HTTP server bound to 127.0.0.1 that
//! serves the embedded page, reads projects, renders panels, and lands every change through the same
//! `ops_api` commit path the CLI and MCP use. Live updates reach the page over server-sent events
//! fed by the store's watcher, so an agent's write through the CLI or MCP shows without a reload.

use std::{
    collections::{HashMap, VecDeque},
    io::{self, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use storyboard_core::{Author, Op, RenderMode};
use storyboard_store::{Change, Workspace, index, open, open_workspace, watch};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::ops_api::{self, ApiError};

const INDEX_HTML: &str = include_str!("../../web/index.html");
const APP_JS: &str = include_str!("../../web/app.js");
const APP_CSS: &str = include_str!("../../web/app.css");

/// Largest request body accepted: a batch of ops, never a file upload.
const MAX_BODY: u64 = 8 * 1024 * 1024;
/// Rendered panels kept in memory. Bounded, so memory does not grow with projects opened.
const RENDER_CACHE_ENTRIES: usize = 192;
/// How often the watcher thread re-reads the workspace folder for added or removed projects.
const RESCAN_EVERY: Duration = Duration::from_secs(3);

pub struct ServeOptions {
    pub workspace: PathBuf,
    pub port: u16,
    pub open_browser: bool,
}

struct State {
    root: PathBuf,
    port: u16,
    clients: Mutex<Vec<Sender<String>>>,
    renders: Mutex<RenderCache>,
}

pub fn run(options: ServeOptions) -> Result<(), ApiError> {
    let root = options.workspace.canonicalize().map_err(|error| {
        ops_api::validation(format!(
            "workspace {}: {error}",
            options.workspace.display()
        ))
    })?;
    open_workspace(&root)?;
    let address = SocketAddr::from(([127, 0, 0, 1], options.port));
    let server = Server::http(address)
        .map_err(|error| ops_api::validation(format!("could not listen on {address}: {error}")))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|address| address.port())
        .unwrap_or(options.port);
    let state = Arc::new(State {
        root,
        port,
        clients: Mutex::new(Vec::new()),
        renders: Mutex::new(RenderCache::default()),
    });
    let url = format!("http://127.0.0.1:{port}/");
    eprintln!(
        "storyboard workbench: {url}  (workspace {})",
        state.root.display()
    );
    eprintln!("press Ctrl+C to stop");
    {
        let state = Arc::clone(&state);
        thread::spawn(move || watch_loop(&state));
    }
    if options.open_browser {
        open_in_browser(&url);
    }
    for request in server.incoming_requests() {
        let state = Arc::clone(&state);
        thread::spawn(move || handle(&state, request));
    }
    Ok(())
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(error) = result {
        eprintln!("could not open a browser ({error}); open {url} yourself");
    }
}

// ---------------------------------------------------------------- live updates

fn broadcast(state: &State, event: &str, data: &Value) {
    let frame = format!("event: {event}\ndata: {data}\n\n");
    let mut clients = state
        .clients
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clients.retain(|client| client.send(frame.clone()).is_ok());
}

fn project_list(root: &Path) -> Vec<PathBuf> {
    open_workspace(root)
        .map(|workspace| workspace.projects)
        .unwrap_or_default()
}

fn watch_loop(state: &State) {
    let mut last_versions: HashMap<PathBuf, String> = HashMap::new();
    loop {
        let projects = project_list(&state.root);
        let workspace = Workspace {
            root: state.root.clone(),
            projects: projects.clone(),
        };
        let (watcher, changes) = match watch(&workspace) {
            Ok(pair) => pair,
            Err(error) => {
                eprintln!("watch failed: {error}; retrying");
                thread::sleep(RESCAN_EVERY);
                continue;
            }
        };
        broadcast(state, "workspace", &json!({}));
        let mut rescan_at = Instant::now();
        loop {
            match changes.recv_timeout(Duration::from_millis(500)) {
                Ok(Change::Project { dir, version }) => {
                    if last_versions.get(&dir) != Some(&version) {
                        last_versions.insert(dir.clone(), version.clone());
                        let (author, summary) = commit_for(&dir, &version);
                        broadcast(
                            state,
                            "project",
                            &json!({"project": project_name(&dir), "version": version, "author": author, "summary": summary}),
                        );
                    }
                }
                Ok(Change::Source { dir, path }) => {
                    broadcast(
                        state,
                        "source",
                        &json!({"project": project_name(&dir), "path": path}),
                    );
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if rescan_at.elapsed() >= RESCAN_EVERY {
                if project_list(&state.root) != projects {
                    break;
                }
                rescan_at = Instant::now();
            }
        }
        drop(watcher);
    }
}

/// The commit that produced `version`: its author and summary. The document lands before its history
/// record, so this waits briefly for the record; a hand edit has none and reports no author.
fn commit_for(dir: &Path, version: &str) -> (Option<String>, Option<String>) {
    for _ in 0..12 {
        if let Ok(records) = storyboard_store::history(dir, 8)
            && let Some(record) = records.into_iter().find(|record| record.version == version)
        {
            return (Some(author_label(&record.author)), Some(record.summary));
        }
        thread::sleep(Duration::from_millis(25));
    }
    (None, None)
}

fn author_label(author: &Author) -> String {
    match author {
        Author::Human => "human".into(),
        Author::Agent { agent, .. } => format!("agent:{}", agent.name),
    }
}

// ---------------------------------------------------------------- requests

fn handle(state: &State, request: Request) {
    if !host_is_local(&request, state.port) {
        let _ = request.respond(text_response(403, "workbench answers on 127.0.0.1 only"));
        return;
    }
    let (path, query) = split_url(request.url());
    let method = request.method().clone();
    if method == Method::Post && !origin_is_local(&request, state.port) {
        let _ = request.respond(text_response(403, "cross-origin write refused"));
        return;
    }
    match (method, path.as_str()) {
        (Method::Get, "/") | (Method::Get, "/index.html") => {
            let _ = request.respond(asset(INDEX_HTML, "text/html; charset=utf-8"));
        }
        (Method::Get, "/app.js") => {
            let _ = request.respond(asset(APP_JS, "text/javascript; charset=utf-8"));
        }
        (Method::Get, "/app.css") => {
            let _ = request.respond(asset(APP_CSS, "text/css; charset=utf-8"));
        }
        (Method::Get, "/api/events") => events(state, request),
        (Method::Get, "/api/panel.png") => {
            let response = panel_png(state, &query);
            respond_bytes(request, response);
        }
        (Method::Get, "/api/thumb.png") => {
            let response = thumbnail(state, &query);
            respond_bytes(request, response);
        }
        (Method::Get, route) => {
            let result = match route {
                "/api/workspace" => workspace_index(state),
                "/api/project" => project_state(state, &query),
                "/api/history" => history(state, &query),
                "/api/schema" => ops_api::schema(query.get("op").map(String::as_str)),
                _ => {
                    let _ = request.respond(text_response(404, "not found"));
                    return;
                }
            };
            respond_json(request, result);
        }
        (Method::Post, route) => {
            let mut request = request;
            let body = read_body(&mut request);
            let result = body.and_then(|body| match route {
                "/api/commit" => commit(state, body),
                "/api/undo" => undo(state, body),
                _ => Err(ops_api::validation(format!("no write route {route}"))),
            });
            respond_json(request, result);
        }
        _ => {
            let _ = request.respond(text_response(405, "method not allowed"));
        }
    }
}

/// Server-sent events, written straight to the connection and flushed per event. tiny_http's own
/// response path buffers chunked bodies, which would hold events back.
fn events(state: &State, request: Request) {
    let (sender, receiver) = mpsc::channel::<String>();
    state
        .clients
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(sender);
    let mut writer = request.into_writer();
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n: connected\n\n";
    if writer
        .write_all(head.as_bytes())
        .and_then(|()| writer.flush())
        .is_err()
    {
        return;
    }
    loop {
        let frame = match receiver.recv_timeout(Duration::from_secs(15)) {
            Ok(frame) => frame,
            Err(RecvTimeoutError::Timeout) => ": keep-alive\n\n".to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if writer
            .write_all(frame.as_bytes())
            .and_then(|()| writer.flush())
            .is_err()
        {
            return;
        }
    }
}

fn workspace_index(state: &State) -> Result<Value, ApiError> {
    let workspace = open_workspace(&state.root)?;
    let entries = index(&workspace)?;
    let projects: Vec<Value> = entries
        .into_iter()
        .map(|entry| {
            let name = project_name(&entry.path);
            let mut value = serde_json::to_value(&entry).unwrap_or(Value::Null);
            if let Value::Object(map) = &mut value {
                map.remove("path");
                map.insert("project".into(), Value::String(name.clone()));
                let thumb = map.remove("thumbnail").filter(|value| !value.is_null());
                map.insert(
                    "thumbnail".into(),
                    match thumb {
                        Some(_) => {
                            Value::String(format!("/api/thumb.png?project={}", encode(&name)))
                        }
                        None => Value::Null,
                    },
                );
            }
            value
        })
        .collect();
    Ok(
        json!({"root": state.root.file_name().map(|name| name.to_string_lossy().to_string()), "projects": projects}),
    )
}

fn project_state(state: &State, query: &HashMap<String, String>) -> Result<Value, ApiError> {
    let dir = project_dir(state, query)?;
    let loaded = open(&dir)?;
    let cut = query
        .get("cut")
        .map(String::as_str)
        .filter(|cut| !cut.is_empty());
    let sequence = ops_api::show(&dir, cut)?;
    Ok(json!({
        "project": project_name(&dir),
        "version": loaded.version,
        "document": loaded.project,
        "sequence": {
            "cut": sequence.get("cut"),
            "frames": sequence.get("frames"),
            "items": sequence.get("shots"),
            "warnings": sequence.get("warnings"),
        },
    }))
}

fn history(state: &State, query: &HashMap<String, String>) -> Result<Value, ApiError> {
    let dir = project_dir(state, query)?;
    let limit = query
        .get("limit")
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(50usize)
        .min(500);
    ops_api::history_result(&dir, limit, false)
}

fn commit(state: &State, body: Value) -> Result<Value, ApiError> {
    let dir = body_project(state, &body)?;
    let base_version = body
        .get("base_version")
        .and_then(Value::as_str)
        .ok_or(ApiError::MissingBaseVersion)?;
    let ops_value = body
        .get("ops")
        .cloned()
        .ok_or_else(|| ops_api::validation("ops is required"))?;
    let ops: Vec<Op> = serde_json::from_value(ops_value)
        .map_err(|error| ops_api::validation(format!("ops: {error}")))?;
    let note = body.get("note").and_then(Value::as_str).map(str::to_string);
    let result = ops_api::commit_ops(&dir, base_version, ops, Author::Human, note)?;
    with_document(&dir, result)
}

fn undo(state: &State, body: Value) -> Result<Value, ApiError> {
    let dir = body_project(state, &body)?;
    let base_version = body
        .get("base_version")
        .and_then(Value::as_str)
        .ok_or(ApiError::MissingBaseVersion)?;
    let steps = body
        .get("steps")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .clamp(1, 100) as usize;
    let result = ops_api::undo_ops(&dir, base_version, Author::Human, steps)?;
    with_document(&dir, result)
}

/// Write results carry the new document so the page never needs a second round trip.
fn with_document(dir: &Path, mut result: Value) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    if let Value::Object(map) = &mut result {
        map.insert("document".into(), json!(loaded.project));
        map.insert("version".into(), Value::String(loaded.version));
    }
    Ok(result)
}

// ---------------------------------------------------------------- images

struct Bytes {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    extra: Vec<Header>,
}

fn panel_png(state: &State, query: &HashMap<String, String>) -> Bytes {
    match render_png(state, query) {
        Ok((png, warnings)) => Bytes {
            status: 200,
            content_type: "image/png",
            body: png,
            extra: vec![
                header("Cache-Control", "private, max-age=31536000, immutable"),
                header("X-Render-Warnings", &warnings),
            ],
        },
        Err(error) => error_bytes(error),
    }
}

fn render_png(
    state: &State,
    query: &HashMap<String, String>,
) -> Result<(Vec<u8>, String), ApiError> {
    let dir = project_dir(state, query)?;
    let loaded = open(&dir)?;
    let get = |key: &str| query.get(key).cloned().filter(|value| !value.is_empty());
    let (shot, take, panel) =
        panel_selection(&loaded.project, get("shot"), get("take"), get("panel"))?;
    let width: u32 = get("width")
        .and_then(|width| width.parse().ok())
        .unwrap_or(480)
        .clamp(16, 4096);
    let mode = match get("mode").as_deref() {
        Some("board") => RenderMode::Board,
        _ => RenderMode::Stage,
    };
    let key = render_key(
        &loaded.project,
        &dir,
        &shot,
        &take,
        &panel,
        width,
        matches!(mode, RenderMode::Board),
    );
    if let Some(hit) = state
        .renders
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
    {
        return Ok(hit);
    }
    let rendered =
        storyboard_core::render_panel(&loaded.project, &dir, &shot, &take, &panel, width, mode)?;
    let warnings = serde_json::to_string(&rendered.warnings).unwrap_or_else(|_| "[]".into());
    let warnings = warnings.replace(['\r', '\n'], " ");
    let entry = (rendered.png, warnings);
    state
        .renders
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .put(key, entry.clone());
    Ok(entry)
}

/// A shot alone means its selected take's first panel; a shot and take mean that take's first panel.
fn panel_selection(
    project: &storyboard_core::Project,
    shot: Option<String>,
    take: Option<String>,
    panel: Option<String>,
) -> Result<(String, String, String), ApiError> {
    let shot_id = shot.ok_or_else(|| ops_api::validation("shot is required"))?;
    let found = project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .find(|candidate| candidate.id == shot_id)
        .ok_or_else(|| ops_api::validation(format!("unknown shot {shot_id}")))?;
    let take_id = take.unwrap_or_else(|| found.selected_take.clone());
    let panel_id = match panel {
        Some(panel) => panel,
        None => found
            .takes
            .iter()
            .find(|candidate| candidate.id == take_id)
            .and_then(|take| take.panels.first())
            .map(|panel| panel.id.clone())
            .ok_or_else(|| ops_api::validation(format!("take {take_id} has no panels")))?,
    };
    ops_api::target(project, Some(shot_id), Some(take_id), Some(panel_id), None)
}

/// Content key: the panel, its shot's caption fields, the format and its source files' modified
/// times, so a render is reused until something it draws changes.
fn render_key(
    project: &storyboard_core::Project,
    dir: &Path,
    shot_id: &str,
    take_id: &str,
    panel_id: &str,
    width: u32,
    board: bool,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(dir.to_string_lossy().as_bytes());
    hasher.update(format!("{shot_id}/{take_id}/{panel_id}/{width}/{board}").as_bytes());
    hasher.update(serde_json::to_vec(&project.format).unwrap_or_default());
    hasher.update(project.fps.to_le_bytes());
    for (number, shot) in project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .enumerate()
    {
        if shot.id != shot_id {
            continue;
        }
        hasher.update(number.to_le_bytes());
        if board {
            let caption = json!([
                shot.title,
                shot.action,
                shot.dialogue,
                shot.speaker,
                shot.duration
            ]);
            hasher.update(caption.to_string().as_bytes());
        }
        for take in shot.takes.iter().filter(|take| take.id == take_id) {
            for panel in take.panels.iter().filter(|panel| panel.id == panel_id) {
                hasher.update(serde_json::to_vec(panel).unwrap_or_default());
                if let Ok(paths) =
                    storyboard_core::panel_source_paths(project, shot_id, take_id, panel_id)
                {
                    for path in paths {
                        let modified = std::fs::metadata(dir.join(&path))
                            .and_then(|meta| meta.modified())
                            .ok()
                            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|time| time.as_nanos())
                            .unwrap_or(0);
                        hasher.update(format!("{path}@{modified}").as_bytes());
                    }
                }
            }
        }
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn thumbnail(state: &State, query: &HashMap<String, String>) -> Bytes {
    let result = (|| -> Result<Vec<u8>, ApiError> {
        let dir = project_dir(state, query)?;
        let workspace = Workspace {
            root: state.root.clone(),
            projects: vec![dir.clone()],
        };
        let entry = index(&workspace)?
            .into_iter()
            .next()
            .ok_or_else(|| ops_api::validation("project not in index"))?;
        let path = entry
            .thumbnail
            .ok_or_else(|| ops_api::validation("project has no thumbnail"))?;
        let path = if path.is_absolute() {
            path
        } else {
            dir.join(path)
        };
        std::fs::read(&path).map_err(|error| ops_api::validation(format!("thumbnail: {error}")))
    })();
    match result {
        Ok(body) => Bytes {
            status: 200,
            content_type: "image/png",
            body,
            extra: vec![header("Cache-Control", "no-cache")],
        },
        Err(error) => error_bytes(error),
    }
}

#[derive(Default)]
struct RenderCache {
    entries: HashMap<String, (Vec<u8>, String)>,
    order: VecDeque<String>,
}

impl RenderCache {
    fn get(&mut self, key: &str) -> Option<(Vec<u8>, String)> {
        let hit = self.entries.get(key).cloned()?;
        if let Some(position) = self.order.iter().position(|entry| entry == key) {
            let key = self.order.remove(position).unwrap_or_default();
            self.order.push_back(key);
        }
        Some(hit)
    }

    fn put(&mut self, key: String, value: (Vec<u8>, String)) {
        if self.entries.insert(key.clone(), value).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > RENDER_CACHE_ENTRIES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }
}

// ---------------------------------------------------------------- helpers

fn project_name(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Resolves a project by folder name, and only among the workspace's own projects.
fn resolve_project(state: &State, name: &str) -> Result<PathBuf, ApiError> {
    project_list(&state.root)
        .into_iter()
        .find(|dir| project_name(dir) == name)
        .ok_or_else(|| ops_api::validation(format!("no project named {name:?} in this workspace")))
}

fn project_dir(state: &State, query: &HashMap<String, String>) -> Result<PathBuf, ApiError> {
    let name = query
        .get("project")
        .ok_or_else(|| ops_api::validation("project is required"))?;
    resolve_project(state, name)
}

fn body_project(state: &State, body: &Value) -> Result<PathBuf, ApiError> {
    let name = body
        .get("project")
        .and_then(Value::as_str)
        .ok_or_else(|| ops_api::validation("project is required"))?;
    resolve_project(state, name)
}

fn read_body(request: &mut Request) -> Result<Value, ApiError> {
    let mut bytes = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| ops_api::validation(format!("request body: {error}")))?;
    if bytes.len() as u64 > MAX_BODY {
        return Err(ops_api::validation("request body is larger than 8 MB"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| ops_api::validation(format!("request body is not JSON: {error}")))
}

fn status_for(value: &Value) -> u16 {
    match value.pointer("/error/kind").and_then(Value::as_str) {
        Some("conflict") => 409,
        Some("not_found") => 404,
        Some("validation") | Some("usage") | Some("authorship") | Some("empty_commit") => 400,
        Some("render") | Some("compile") => 422,
        _ => 500,
    }
}

fn respond_json(request: Request, result: Result<Value, ApiError>) {
    let (status, body) = match result {
        Ok(value) => (200, value),
        Err(error) => {
            let value = ops_api::map_error(error);
            (status_for(&value), value)
        }
    };
    let response = Response::from_string(body.to_string())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = request.respond(response);
}

fn respond_bytes(request: Request, bytes: Bytes) {
    let mut response = Response::from_data(bytes.body)
        .with_status_code(bytes.status)
        .with_header(header("Content-Type", bytes.content_type));
    for extra in bytes.extra {
        response = response.with_header(extra);
    }
    let _ = request.respond(response);
}

fn error_bytes(error: ApiError) -> Bytes {
    let value = ops_api::map_error(error);
    Bytes {
        status: status_for(&value),
        content_type: "application/json",
        body: value.to_string().into_bytes(),
        extra: vec![header("Cache-Control", "no-store")],
    }
}

fn asset(body: &'static str, content_type: &str) -> Response<io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-cache"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
}

fn text_response(status: u16, body: &str) -> Response<io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap_or_else(|_| {
        Header::from_bytes(&b"X-Invalid"[..], &b"1"[..]).expect("static header")
    })
}

fn header_value<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|header| header.field.equiv(name))
        .map(|header| header.value.as_str())
}

/// Refuses requests whose Host is not this loopback server, which blocks DNS rebinding.
fn host_is_local(request: &Request, port: u16) -> bool {
    match header_value(request, "Host") {
        Some(host) => local_authority(host, port),
        None => false,
    }
}

/// Writes must come from the page itself (or a client that sends no Origin, such as curl).
fn origin_is_local(request: &Request, port: u16) -> bool {
    match header_value(request, "Origin") {
        None => true,
        Some(origin) => origin
            .strip_prefix("http://")
            .is_some_and(|authority| local_authority(authority, port)),
    }
}

fn local_authority(authority: &str, port: u16) -> bool {
    [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
        .iter()
        .any(|allowed| authority.eq_ignore_ascii_case(allowed))
}

fn split_url(url: &str) -> (String, HashMap<String, String>) {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let pairs = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect();
    (path.to_string(), pairs)
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        let escaped = (byte == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (byte, escaped) {
            (_, Some(decoded)) => {
                out.push(decoded);
                index += 3;
            }
            (b'+', None) => {
                out.push(b' ');
                index += 1;
            }
            (other, None) => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_query_values() {
        let (path, query) =
            split_url("/api/project?project=night%20station&cut=&x=a+b&bad=%zz&end=%4");
        assert_eq!(path, "/api/project");
        assert_eq!(query["project"], "night station");
        assert_eq!(query["cut"], "");
        assert_eq!(query["x"], "a b");
        assert_eq!(query["bad"], "%zz");
        assert_eq!(query["end"], "%4");
    }

    #[test]
    fn only_loopback_authorities_are_local() {
        assert!(local_authority("127.0.0.1:7420", 7420));
        assert!(local_authority("localhost:7420", 7420));
        assert!(!local_authority("evil.example:7420", 7420));
        assert!(!local_authority("127.0.0.1:80", 7420));
    }

    #[test]
    fn render_cache_is_bounded() {
        let mut cache = RenderCache::default();
        for number in 0..(RENDER_CACHE_ENTRIES + 10) {
            cache.put(number.to_string(), (vec![0; 4], String::new()));
        }
        assert_eq!(cache.entries.len(), RENDER_CACHE_ENTRIES);
        assert!(cache.get("0").is_none());
        assert!(cache.get(&(RENDER_CACHE_ENTRIES + 9).to_string()).is_some());
    }
}
