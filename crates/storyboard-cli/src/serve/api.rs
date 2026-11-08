//! JSON routes: the workspace index, a project's state and history, and writes through ops_api.

use std::{collections::HashMap, path::Path};

use serde_json::{Value, json};
use storyboard_core::{Author, Op};
use storyboard_store::{index, open, open_workspace};

use super::http::encode;
use super::{State, body_project, project_dir, project_name};
use crate::ops_api::{self, ApiError};

pub(super) fn workspace_index(state: &State) -> Result<Value, ApiError> {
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

pub(super) fn project_state(
    state: &State,
    query: &HashMap<String, String>,
) -> Result<Value, ApiError> {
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

pub(super) fn history(state: &State, query: &HashMap<String, String>) -> Result<Value, ApiError> {
    let dir = project_dir(state, query)?;
    let limit = query
        .get("limit")
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(50usize)
        .min(500);
    ops_api::history_result(&dir, limit, false)
}

pub(super) fn commit(state: &State, body: Value) -> Result<Value, ApiError> {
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

pub(super) fn undo(state: &State, body: Value) -> Result<Value, ApiError> {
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
pub(super) fn with_document(dir: &Path, mut result: Value) -> Result<Value, ApiError> {
    let loaded = open(dir)?;
    if let Value::Object(map) = &mut result {
        map.insert("document".into(), json!(loaded.project));
        map.insert("version".into(), Value::String(loaded.version));
    }
    Ok(result)
}
