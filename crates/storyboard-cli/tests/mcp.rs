use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use assert_cmd::cargo::cargo_bin;
use serde_json::{Value, json};
use tempfile::TempDir;

pub struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl Mcp {
    pub fn start(workspace: &std::path::Path, client_name: &str) -> Self {
        let mut child = Command::new(cargo_bin("storyboard"))
            .args(["mcp", workspace.to_str().expect("UTF-8 workspace")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start MCP server");
        let input = child.stdin.take().expect("MCP stdin");
        let output = BufReader::new(child.stdout.take().expect("MCP stdout"));
        let mut mcp = Self {
            child,
            input,
            output,
            next_id: 1,
        };
        let initialized = mcp.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": client_name, "version": "test"}
            }),
        );
        assert!(
            initialized.get("result").is_some(),
            "initialize: {initialized}"
        );
        mcp.notify("notifications/initialized", json!({}));
        mcp
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            let bytes = self.output.read_line(&mut line).expect("read MCP response");
            assert!(bytes > 0, "MCP closed stdout while waiting for {method}");
            let response: Value = serde_json::from_str(&line).expect("MCP JSON response");
            if response.get("id") == Some(&json!(id)) {
                return response;
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": arguments}))
    }

    fn send(&mut self, value: Value) {
        writeln!(self.input, "{value}").expect("write MCP request");
        self.input.flush().expect("flush MCP request");
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn create_project() -> (TempDir, std::path::PathBuf, String) {
    let workspace = TempDir::new().expect("workspace");
    let project = workspace.path().join("story");
    let output = Command::new(cargo_bin("storyboard"))
        .args([
            "new",
            project.to_str().expect("UTF-8 project"),
            "--title",
            "MCP story",
        ])
        .output()
        .expect("create project");
    assert!(
        output.status.success(),
        "new: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let created: Value = serde_json::from_slice(&output.stdout).expect("new JSON");
    (
        workspace,
        project,
        created["version"].as_str().expect("version").into(),
    )
}

pub fn result(response: &Value) -> Value {
    response["result"].as_object().expect("MCP result");
    serde_json::from_str(
        response
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .expect("tool text content"),
    )
    .expect("tool JSON content")
}

pub fn error(response: &Value) -> Value {
    assert_eq!(
        response.pointer("/result/isError"),
        Some(&json!(true)),
        "{response}"
    );
    result(response)
}

#[test]
fn mcp_tools_list_mirrors_every_cli_verb() {
    let (workspace, _project, _version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let listed = mcp.request("tools/list", json!({}));
    let names: BTreeSet<_> = listed["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let expected: BTreeSet<_> = [
        "new",
        "add_scene",
        "add_shot",
        "add_panel",
        "add_text",
        "add_image",
        "import",
        "sources",
        "add_take",
        "add_cut",
        "update_cut",
        "remove_cut",
        "add_clip",
        "update_clip",
        "remove_clip",
        "set_shot",
        "move_shot",
        "select_take",
        "trim",
        "undo",
        "history",
        "show",
        "panel_image",
        "cut_sheet",
        "note",
        "reply",
        "resolve",
        "notes",
        "schema",
    ]
    .into_iter()
    .collect();
    assert!(
        expected.is_subset(&names),
        "missing: {:?}",
        expected.difference(&names).collect::<Vec<_>>()
    );
}

#[test]
fn mcp_internal_ops_are_hidden_and_refused() {
    let (workspace, project, version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let schema = result(&mcp.tool("schema", json!({})));
    assert!(schema.to_string().contains("add_scene"));
    assert!(!schema.to_string().contains("restore_changes"));
    let rejected = error(&mcp.tool(
        "apply",
        json!({"project": project, "base_version": version, "ops": [{"restore_changes": {"changes": []}}]}),
    ));
    assert_eq!(rejected["error"]["kind"], "validation");
    assert!(
        rejected["error"]["message"]
            .as_str()
            .expect("message")
            .contains("internal")
    );
}

#[test]
fn mcp_serves_working_agreement() {
    let (workspace, _project, _version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let response = mcp.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Codex", "version": "test"}}),
    );
    let instructions = response["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.contains("Read"));
    assert!(instructions.contains("base_version"));
    assert!(instructions.contains("stick"));
}

#[test]
fn mcp_panel_image_returns_image_block_and_refuses_project_json_output() {
    let (workspace, project, version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let scene = result(&mcp.tool(
        "add_scene",
        json!({"project": project, "base_version": version, "title": "Opening"}),
    ));
    let version = scene["version"].as_str().expect("version");
    let shot = result(&mcp.tool("add_shot", json!({"project": project, "base_version": version, "scene": "scene-1", "title": "Arrival"})));
    let version = shot["version"].as_str().expect("version");
    let rendered = mcp.tool(
        "panel_image",
        json!({"project": project, "at": "1", "width": 64, "mode": "stage"}),
    );
    assert_eq!(
        rendered.pointer("/result/content/0/type"),
        Some(&json!("image"))
    );
    assert_eq!(
        rendered.pointer("/result/content/1/type"),
        Some(&json!("text"))
    );
    let project_json = project.join("project.json");
    let rejected = error(&mcp.tool(
        "panel_image",
        json!({"project": project, "at": "1", "out": project_json, "width": 64, "mode": "stage"}),
    ));
    assert_eq!(rejected["error"]["kind"], "validation");
    assert!(
        fs::read_to_string(project.join("project.json"))
            .expect("project")
            .contains("nb-storyboard/v1")
    );
    assert!(version.len() > 10);
}

#[test]
fn mcp_writes_are_compact_and_default_author_from_client() {
    let (workspace, project, version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let write = result(&mcp.tool(
        "add_scene",
        json!({"project": project, "base_version": version, "title": "Opening"}),
    ));
    assert_eq!(write["ids"]["scene"], "scene-1");
    assert!(write["version"].is_string());
    assert!(write["summary"].is_string());
    assert!(write.get("project").is_none());
    let note = result(&mcp.tool(
        "note",
        json!({"project": project, "base_version": write["version"], "text": "Check the door"}),
    ));
    assert_eq!(note["ids"]["sticky"], "sticky-1");
    let shown = result(&mcp.tool("show", json!({"project": project})));
    assert_eq!(shown["stickies"][0]["author"]["agent"]["name"], "codex");
}

#[test]
fn mcp_layer_schema_is_exposed_and_errors_have_contract_fields() {
    let (workspace, project, _version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let schema = result(&mcp.tool("schema", json!({"project": project})));
    assert!(schema["layers"].is_object());
    for layer_type in ["image", "text", "solid", "box"] {
        assert!(
            schema.to_string().contains(layer_type),
            "missing {layer_type} schema"
        );
    }
    let rejected = error(&mcp.tool("show", json!({"project": project, "cut": "unknown"})));
    for key in ["kind", "message", "hint", "valid"] {
        assert!(
            rejected["error"].get(key).is_some(),
            "missing {key}: {rejected}"
        );
    }
}

#[test]
fn mcp_forged_sticky_author_is_refused() {
    let (workspace, project, version) = create_project();
    let mut mcp = Mcp::start(workspace.path(), "Codex");
    let rejected = error(&mcp.tool(
        "apply",
        json!({
            "project": project,
            "base_version": version,
            "ops": [{"add_sticky": {"id": null, "text": "forged", "kind": "note", "author": "human", "pin": "none", "created": "2026-11-07T00:00:00Z"}}]
        }),
    ));
    assert_eq!(rejected["error"]["kind"], "authorship");
    assert!(
        rejected["error"]["message"]
            .as_str()
            .expect("message")
            .contains("own author")
    );
}
