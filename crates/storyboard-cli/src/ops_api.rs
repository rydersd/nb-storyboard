use std::path::Path;

use serde_json::{Value, json};
use storyboard_core::{AgentAuthor, Author, Format, Op, OpError, ValidationIssue};
use storyboard_store::{CommitError, StoreError, commit, create, undo};

#[derive(Debug)]
pub enum ApiError {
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
) -> Result<Value, ApiError> {
    for op in &ops {
        op.check_public()?;
    }
    let record = commit(dir, base_version, ops, author, None)?;
    Ok(json!({ "version": record.version, "summary": record.summary, "rebased": record.rebased }))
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
pub fn map_error(error: ApiError) -> Value {
    let (kind, message, hint, valid, issues) = match error {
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
        }) => (
            "conflict",
            reason,
            "read the current version and retry the edit".into(),
            Vec::new(),
            vec![json!({"current_version": current_version, "intervening": intervening})],
        ),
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
    if !valid.is_empty() {
        body.insert("valid".into(), json!(valid));
    }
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
