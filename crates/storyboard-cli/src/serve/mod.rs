//! `storyboard serve`: the local workbench. A small synchronous HTTP server bound to 127.0.0.1 that
//! serves the embedded page, reads projects, renders panels, and lands every change through the same
//! `ops_api` commit path the CLI and MCP use. Live updates reach the page over server-sent events
//! fed by the store's watcher, so an agent's write through the CLI or MCP shows without a reload.

mod api;
mod assets;
mod events;
mod http;
mod render;

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
    time::Duration,
};

use serde_json::Value;
use storyboard_store::open_workspace;
use tiny_http::{Method, Request, Server};

use crate::ops_api::{self, ApiError};
use api::{commit, history, project_state, undo, workspace_index};
use events::{events, project_list, watch_loop};
use http::{
    asset, host_is_local, origin_is_local, read_body, respond_bytes, respond_json, split_url,
    text_response,
};
use render::{RenderCache, panel_png, thumbnail};

/// Rendered panels kept in memory. Bounded, so memory does not grow with projects opened.
pub(super) const RENDER_CACHE_ENTRIES: usize = 192;
/// How often the watcher thread re-reads the workspace folder for added or removed projects.
pub(super) const RESCAN_EVERY: Duration = Duration::from_secs(3);

pub struct ServeOptions {
    pub workspace: PathBuf,
    pub port: u16,
    pub open_browser: bool,
}

pub(super) struct State {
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

// ---------------------------------------------------------------- helpers

pub(super) fn project_name(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Resolves a project by folder name, and only among the workspace's own projects.
pub(super) fn resolve_project(state: &State, name: &str) -> Result<PathBuf, ApiError> {
    project_list(&state.root)
        .into_iter()
        .find(|dir| project_name(dir) == name)
        .ok_or_else(|| ops_api::validation(format!("no project named {name:?} in this workspace")))
}

pub(super) fn project_dir(
    state: &State,
    query: &HashMap<String, String>,
) -> Result<PathBuf, ApiError> {
    let name = query
        .get("project")
        .ok_or_else(|| ops_api::validation("project is required"))?;
    resolve_project(state, name)
}

pub(super) fn body_project(state: &State, body: &Value) -> Result<PathBuf, ApiError> {
    let name = body
        .get("project")
        .and_then(Value::as_str)
        .ok_or_else(|| ops_api::validation("project is required"))?;
    resolve_project(state, name)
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
                _ if !route.starts_with("/api/") => {
                    let response = match assets::lookup(route) {
                        Some((bytes, kind)) => asset(bytes, kind),
                        None => text_response(404, "not found"),
                    };
                    let _ = request.respond(response);
                    return;
                }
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
