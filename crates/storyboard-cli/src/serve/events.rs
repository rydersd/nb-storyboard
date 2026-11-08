//! Live updates: the store watcher feeds server-sent events to every open page.

use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use storyboard_core::Author;
use storyboard_store::{Change, Workspace, open_workspace, watch};
use tiny_http::Request;

use super::{RESCAN_EVERY, State, project_name};

pub(super) fn broadcast(state: &State, event: &str, data: &Value) {
    let frame = format!("event: {event}\ndata: {data}\n\n");
    let mut clients = state
        .clients
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clients.retain(|client| client.send(frame.clone()).is_ok());
}

pub(super) fn project_list(root: &Path) -> Vec<PathBuf> {
    open_workspace(root)
        .map(|workspace| workspace.projects)
        .unwrap_or_default()
}

pub(super) fn watch_loop(state: &State) {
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
pub(super) fn commit_for(dir: &Path, version: &str) -> (Option<String>, Option<String>) {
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

pub(super) fn author_label(author: &Author) -> String {
    match author {
        Author::Human => "human".into(),
        Author::Agent { agent, .. } => format!("agent:{}", agent.name),
    }
}

/// Server-sent events, written straight to the connection and flushed per event. tiny_http's own
/// response path buffers chunked bodies, which would hold events back.
pub(super) fn events(state: &State, request: Request) {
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
