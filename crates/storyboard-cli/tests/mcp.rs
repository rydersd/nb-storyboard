use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use storyboard_cli::ops_api;
use storyboard_store::StoreError;
use tempfile::TempDir;

const FIXTURE: &[u8] = include_bytes!("../../storyboard-core/tests/fixtures/small.json");

fn workspace() -> (TempDir, std::path::PathBuf) {
    let workspace = TempDir::new().expect("temporary workspace");
    let project = workspace.path().join("fixture");
    fs::create_dir(&project).expect("fixture directory");
    fs::write(project.join("project.json"), FIXTURE).expect("fixture project");
    let assets = project.join("assets");
    fs::create_dir(&assets).expect("fixture assets directory");
    RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]))
        .save_with_format(assets.join("a.png"), ImageFormat::Png)
        .expect("fixture PNG");
    (workspace, project)
}

fn request(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<impl std::io::Read>,
    value: Value,
) -> Value {
    serde_json::to_writer(&mut *stdin, &value).expect("encode JSON-RPC request");
    writeln!(stdin).expect("terminate JSON-RPC request");
    stdin.flush().expect("flush JSON-RPC request");

    let mut line = String::new();
    reader.read_line(&mut line).expect("read JSON-RPC response");
    assert!(
        !line.is_empty(),
        "MCP server closed stdout before responding"
    );
    serde_json::from_str(&line).expect("JSON-RPC response")
}

fn finish(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn start_mcp(workspace: &Path) -> (Child, ChildStdin, BufReader<std::process::ChildStdout>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .arg("mcp")
        .arg(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn storyboard MCP server");
    let mut stdin = child.stdin.take().expect("MCP stdin");
    let stdout = child.stdout.take().expect("MCP stdout");
    let mut reader = BufReader::new(stdout);
    let initialized = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "mcp-test", "version": "0.1" }
            }
        }),
    );
    assert_eq!(initialized["result"]["serverInfo"]["name"], "storyboard");
    serde_json::to_writer(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .expect("encode initialized notification");
    writeln!(stdin).expect("terminate initialized notification");
    stdin.flush().expect("flush initialized notification");
    (child, stdin, reader)
}

fn call(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<std::process::ChildStdout>,
    id: u64,
    name: &str,
    arguments: Value,
) -> Value {
    request(
        stdin,
        reader,
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
}

fn tool_json(response: &Value) -> Value {
    serde_json::from_str(
        response["result"]["content"][0]["text"]
            .as_str()
            .expect("MCP tool JSON text"),
    )
    .expect("MCP tool JSON")
}

fn current_version(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<std::process::ChildStdout>,
    id: u64,
) -> String {
    tool_json(&call(
        stdin,
        reader,
        id,
        "describe_project",
        json!({ "project": "fixture" }),
    ))["version"]
        .as_str()
        .expect("project version")
        .to_owned()
}

fn sticky(id: &str, author: Value, kind: &str) -> Value {
    json!({
        "id": id, "text": "Sticky", "color": "#ffffff",
        "x": 0.0, "y": 0.0, "width": 100.0, "height": 100.0,
        "author": author, "kind": kind,
        "pinned_to": { "to": "none" }, "created": "2026-11-07T00:00:00Z",
        "resolved": false
    })
}

fn assert_validation(response: Value) {
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(tool_json(&response)["error"]["kind"], "validation");
}

#[cfg(unix)]
fn symlink_dir(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(source, destination)
}

#[cfg(windows)]
fn symlink_dir(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(source, destination)
}

#[test]
fn mcp_round_trip() {
    let (workspace, _project) = workspace();
    let mut child = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .arg("mcp")
        .arg(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn storyboard MCP server");
    let mut stdin = child.stdin.take().expect("MCP stdin");
    let stdout = child.stdout.take().expect("MCP stdout");
    let mut reader = BufReader::new(stdout);

    let initialize = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "mcp-test", "version": "0.1" }
            }
        }),
    );
    assert_eq!(initialize["result"]["serverInfo"]["name"], "storyboard");
    serde_json::to_writer(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .expect("encode initialized notification");
    writeln!(stdin).expect("terminate initialized notification");
    stdin.flush().expect("flush initialized notification");

    let tools = request(
        &mut stdin,
        &mut reader,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
    );
    assert_eq!(
        tools["result"]["tools"]
            .as_array()
            .expect("tools array")
            .len(),
        21
    );

    let project = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "describe_project", "arguments": { "project": "fixture" } }
        }),
    );
    let project: Value = serde_json::from_str(
        project["result"]["content"][0]["text"]
            .as_str()
            .expect("describe_project JSON text"),
    )
    .expect("describe_project JSON result");
    let version = project["version"]
        .as_str()
        .expect("project version")
        .to_owned();

    let changed = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "set_text",
                "arguments": {
                    "project": "fixture",
                    "base_version": version,
                    "scene": "a",
                    "take": "t1",
                    "field": "voice",
                    "value": "new line"
                }
            }
        }),
    );
    let changed = tool_json(&changed);
    assert!(changed["version"].is_string());
    assert_eq!(changed["author"]["who"], "agent");
    assert_eq!(changed["author"]["name"], "mcp-test");

    let stale = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "set_text",
                "arguments": {
                    "project": "fixture",
                    "base_version": version,
                    "scene": "a",
                    "take": "t1",
                    "field": "voice",
                    "value": "stale line"
                }
            }
        }),
    );
    assert_eq!(stale["result"]["isError"], true);
    assert!(
        stale["result"]["content"][0]["text"]
            .as_str()
            .expect("conflict text")
            .contains("overlapping")
    );
    let conflict = tool_json(&stale);
    assert_eq!(
        conflict["error"]["intervening"][0]["ops"][0]["kind"],
        "set_take_text"
    );
    assert!(
        conflict["error"]["intervening"][0]
            .get("inverses")
            .is_none(),
        "{conflict}"
    );

    finish(&mut child);
}

#[test]
fn mcp_rejects_project_outside_workspace() {
    let (workspace, _project) = workspace();
    let outside = TempDir::new().expect("outside project");
    fs::write(outside.path().join("project.json"), FIXTURE).expect("outside fixture project");
    let escaped_project = workspace.path().join("esc");
    symlink_dir(outside.path(), &escaped_project).expect("workspace escape symlink");
    let mut child = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .arg("mcp")
        .arg(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn storyboard MCP server");
    let mut stdin = child.stdin.take().expect("MCP stdin");
    let stdout = child.stdout.take().expect("MCP stdout");
    let mut reader = BufReader::new(stdout);

    request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "mcp-test", "version": "0.1" }
            }
        }),
    );
    serde_json::to_writer(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .expect("encode initialized notification");
    writeln!(stdin).expect("terminate initialized notification");
    stdin.flush().expect("flush initialized notification");

    let rejected = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "describe_project",
                "arguments": { "project": escaped_project }
            }
        }),
    );
    assert_eq!(rejected["result"]["isError"], true);
    let error: Value = serde_json::from_str(
        rejected["result"]["content"][0]["text"]
            .as_str()
            .expect("outside-project error text"),
    )
    .expect("outside-project error JSON");
    assert_eq!(error["error"]["kind"], "not_found");
    assert!(
        error["error"]["id"]
            .as_str()
            .expect("outside-project identifier")
            .starts_with("project/")
    );

    let listed = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "list_projects", "arguments": {} }
        }),
    );
    let listed = tool_json(&listed);
    assert!(
        listed
            .as_array()
            .expect("project list")
            .iter()
            .all(|entry| {
                entry["dir"] != Value::String(outside.path().to_string_lossy().into_owned())
            }),
        "outside project was indexed: {listed}"
    );
    assert!(
        !outside.path().join(".cache").exists(),
        "outside project must not be read or written by list_projects"
    );

    finish(&mut child);
}

#[test]
fn ops_api_not_found_identifiers_use_slashes() {
    let project_error =
        ops_api::map_api_error(StoreError::NotAProject(PathBuf::from("missing")).into());
    assert_eq!(project_error.body["error"]["id"], "project/missing");

    let (_workspace, project) = workspace();
    let frame_error = ops_api::describe_frame(&project, "a", "t1", "missing").unwrap_err();
    let frame_error = ops_api::map_api_error(frame_error);
    assert_eq!(frame_error.body["error"]["id"], "kf/a/t1/missing");
}

#[test]
fn mcp_rejects_empty_author() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let version = current_version(&mut stdin, &mut reader, 2);

    for (id, name, arguments) in [
        (
            3,
            "set_text",
            json!({
                "project": "fixture", "base_version": version, "scene": "a", "take": "t1",
                "field": "voice", "value": "new line", "author_name": ""
            }),
        ),
        (
            4,
            "add_sticky",
            json!({
                "project": "fixture", "base_version": version, "text": "Question", "author_name": ""
            }),
        ),
    ] {
        let response = call(&mut stdin, &mut reader, id, name, arguments);
        assert_eq!(response["result"]["isError"], true, "{name}: {response}");
        let error = tool_json(&response);
        assert_eq!(error["error"]["kind"], "validation", "{name}: {error}");
    }

    let too_long = ops_api::parse_author(format!("agent:{}", "a".repeat(201)))
        .expect_err("author name over 200 bytes must fail");
    assert_eq!(
        ops_api::map_api_error(too_long).body["error"]["kind"],
        "validation"
    );

    finish(&mut child);
}

#[test]
fn mcp_argument_deserialization_errors_return_validation_json() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    for (id, name, arguments) in [
        (2, "describe_project", json!({})),
        (
            3,
            "set_text",
            json!({
                "project": "fixture", "base_version": "not-a-version", "scene": "a",
                "take": "t1", "field": "not_a_field", "value": "line"
            }),
        ),
    ] {
        let response = call(&mut stdin, &mut reader, id, name, arguments);
        assert_eq!(response["result"]["isError"], true, "{name}: {response}");
        let error = tool_json(&response);
        assert_eq!(error["error"]["kind"], "validation", "{name}: {error}");
        assert_eq!(error["error"]["issues"][0]["path"], "arguments");
        assert!(
            error["error"]["issues"][0]["message"]
                .as_str()
                .expect("validation message")
                .starts_with("failed to deserialize parameters:"),
            "{name}: {error}"
        );
    }
    finish(&mut child);
}

#[test]
fn mcp_list_projects_drops_workspace_escape_before_indexing() {
    let root = tempfile::tempdir().expect("workspace parent");
    let workspace = root.path().join("ws");
    let project = workspace.join("fixture");
    let outside = root.path().join("outside");
    fs::create_dir(&workspace).expect("workspace directory");
    fs::create_dir(&project).expect("fixture directory");
    fs::write(project.join("project.json"), FIXTURE).expect("fixture project");
    fs::create_dir(&outside).expect("outside directory");
    fs::write(outside.join("project.json"), FIXTURE).expect("outside fixture project");
    symlink_dir(Path::new("../outside"), &workspace.join("esc")).expect("workspace escape");

    let (mut child, mut stdin, mut reader) = start_mcp(&workspace);
    let response = request(
        &mut stdin,
        &mut reader,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "list_projects", "arguments": {} } }),
    );
    let projects = tool_json(&response);
    assert_eq!(projects.as_array().expect("project list").len(), 1);
    assert!(
        projects
            .as_array()
            .expect("project list")
            .iter()
            .all(|entry| { entry["dir"] != Value::String(outside.to_string_lossy().into_owned()) }),
        "outside project was indexed: {projects}"
    );
    assert!(
        !outside.join(".cache").exists(),
        "outside project must not be read or written by list_projects"
    );

    finish(&mut child);
}

#[test]
fn mcp_frame_image_uses_frame_identifier_and_validates_width() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());

    let missing = call(
        &mut stdin,
        &mut reader,
        2,
        "frame_image",
        json!({ "project": "fixture", "scene": "a", "take": "t1", "keyframe": "missing" }),
    );
    assert_eq!(missing["result"]["isError"], true);
    assert_eq!(tool_json(&missing)["error"]["id"], "kf/a/t1/missing");

    for (id, width) in [(3, 0), (4, 8193)] {
        let response = call(
            &mut stdin,
            &mut reader,
            id,
            "frame_image",
            json!({ "project": "fixture", "scene": "a", "take": "t1", "keyframe": "k1", "width": width }),
        );
        assert_eq!(
            response["result"]["isError"], true,
            "width {width}: {response}"
        );
        assert_eq!(tool_json(&response)["error"]["kind"], "validation");
    }

    finish(&mut child);
}

#[test]
fn mcp_frame_image_accepts_smallest_and_largest_width() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());

    for (id, width, height) in [(2, 1, 1), (3, 8192, 5120)] {
        let response = call(
            &mut stdin,
            &mut reader,
            id,
            "frame_image",
            json!({
                "project": "fixture", "scene": "a", "take": "t1", "keyframe": "k1", "width": width
            }),
        );
        assert_ne!(
            response["result"]["isError"], true,
            "width {width}: {response}"
        );
        let image = tool_json(&response);
        assert_eq!(image["width"], width, "width {width}: {image}");
        assert_eq!(image["height"], height, "width {width}: {image}");
    }

    finish(&mut child);
}

#[test]
fn mcp_manifest_relative_projects_use_manifest_parent() {
    let (workspace, _project) = workspace();
    let manifest = workspace.path().join("workspace.json");
    fs::write(&manifest, json!({ "projects": ["fixture"] }).to_string())
        .expect("workspace manifest");

    let (mut child, mut stdin, mut reader) = start_mcp(&manifest);
    let response = call(
        &mut stdin,
        &mut reader,
        2,
        "describe_project",
        json!({ "project": "fixture" }),
    );
    assert_ne!(response["result"]["isError"], true, "{response}");
    assert_eq!(tool_json(&response)["title"], "Small");

    finish(&mut child);
}

#[test]
fn cli_lists_external_manifest_entry_and_gone_row() {
    let (workspace, local) = workspace();
    let external = tempfile::tempdir().expect("external project root");
    fs::write(external.path().join("project.json"), FIXTURE).expect("external fixture project");
    let missing = workspace.path().join("gone");
    let manifest = workspace.path().join("workspace.json");
    fs::write(
        &manifest,
        json!({ "projects": [local, external.path(), "gone"] }).to_string(),
    )
    .expect("workspace manifest");

    let output = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .args([
            "list-projects",
            manifest.to_str().expect("UTF-8 workspace manifest"),
        ])
        .output()
        .expect("list workspace projects");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let entries: Value = serde_json::from_slice(&output.stdout).expect("project list JSON");
    let entries = entries.as_array().expect("project list array");
    assert!(
        entries
            .iter()
            .any(|entry| entry["dir"] == external.path().to_string_lossy().as_ref()),
        "external manifest project missing: {entries:?}"
    );
    let gone = entries
        .iter()
        .find(|entry| entry["dir"] == missing.to_string_lossy().as_ref())
        .expect("gone manifest row");
    assert!(
        gone["broken"].is_string(),
        "gone row must be broken: {gone}"
    );
}

#[test]
fn cli_accepts_bare_manifest_name() {
    let (workspace, _project) = workspace();
    fs::write(
        workspace.path().join("workspace.json"),
        json!({ "projects": ["fixture"] }).to_string(),
    )
    .expect("workspace manifest");

    let output = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .current_dir(workspace.path())
        .args(["list-projects", "workspace.json"])
        .output()
        .expect("list workspace projects");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout)
            .expect("project list JSON")
            .as_array()
            .expect("project list array")
            .len(),
        1
    );
}

#[test]
fn cli_frame_image_validates_width() {
    let (_workspace, project) = workspace();
    for width in ["0", "8193"] {
        let output = Command::new(env!("CARGO_BIN_EXE_storyboard"))
            .args([
                "frame-image",
                project.to_str().expect("UTF-8 path"),
                "a",
                "t1",
                "k1",
                "--width",
                width,
            ])
            .output()
            .expect("run frame-image");
        assert!(
            !output.status.success(),
            "width {width} unexpectedly succeeded"
        );
        let error: Value = serde_json::from_slice(&output.stderr).expect("CLI error JSON");
        assert_eq!(error["error"]["kind"], "validation");
    }
}

#[test]
fn mcp_tool_schemas_describe_complex_fields() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let response = request(
        &mut stdin,
        &mut reader,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
    );
    let tools = response["result"]["tools"].as_array().expect("tools array");
    for (tool, field) in [
        ("apply", "ops"),
        ("add_layer", "layer"),
        ("set_layer", "patch"),
        ("set_text", "field"),
    ] {
        let schema = &tools
            .iter()
            .find(|candidate| candidate["name"] == tool)
            .expect("named tool")["inputSchema"]["properties"][field];
        assert!(
            schema["description"].is_string(),
            "{tool}.{field}: {schema}"
        );
    }
    let set_text_schema = &tools
        .iter()
        .find(|candidate| candidate["name"] == "set_text")
        .expect("set_text tool")["inputSchema"];
    let field = &set_text_schema["$defs"]["TextFieldInput"];
    assert!(
        field["enum"].is_array(),
        "set_text.field must be an enum: {field}"
    );

    let apply = tools
        .iter()
        .find(|candidate| candidate["name"] == "apply")
        .expect("apply tool");
    let apply_schema = apply["inputSchema"].to_string();
    assert!(
        apply_schema.contains("set_keyframe_field"),
        "apply must publish the operation enum: {apply_schema}"
    );
    let add_layer = tools
        .iter()
        .find(|candidate| candidate["name"] == "add_layer")
        .expect("add_layer tool")["inputSchema"]
        .to_string();
    assert!(
        add_layer.contains("font_size") && add_layer.contains("fill"),
        "add_layer must publish the layer variants: {add_layer}"
    );
    let set_layer = tools
        .iter()
        .find(|candidate| candidate["name"] == "set_layer")
        .expect("set_layer tool")["inputSchema"]
        .to_string();
    assert!(
        set_layer.contains("opacity") && set_layer.contains("font_size"),
        "set_layer must publish patchable layer fields: {set_layer}"
    );

    finish(&mut child);
}

#[test]
fn mcp_initialize_explains_apply_only_ops_and_pin_grammar() {
    let (workspace, _project) = workspace();
    let mut child = Command::new(env!("CARGO_BIN_EXE_storyboard"))
        .arg("mcp")
        .arg(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn storyboard MCP server");
    let mut stdin = child.stdin.take().expect("MCP stdin");
    let stdout = child.stdout.take().expect("MCP stdout");
    let mut reader = BufReader::new(stdout);
    let initialized = request(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": { "name": "Schema Reader", "version": "0.1" }
            }
        }),
    );
    let instructions = initialized["result"]["instructions"]
        .as_str()
        .expect("server instructions");
    assert!(
        instructions.contains("set_keyframe_field"),
        "{instructions}"
    );
    assert!(instructions.contains("layer reorder"), "{instructions}");
    assert!(
        instructions.contains("scene:S, occurrence:CUT/O, keyframe:S/T/K, or none"),
        "{instructions}"
    );
    finish(&mut child);
}

#[test]
fn mcp_apply_cannot_forge_human_sticky() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let version = current_version(&mut stdin, &mut reader, 2);
    let sticky = json!({
        "id": "forged", "text": "Not really human", "color": "#ffffff",
        "x": 0.0, "y": 0.0, "width": 100.0, "height": 100.0,
        "author": { "who": "human" }, "kind": "note",
        "pinned_to": { "to": "none" }, "created": "2026-11-07T00:00:00Z",
        "resolved": false
    });
    let response = call(
        &mut stdin,
        &mut reader,
        3,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{ "op": "add_sticky", "sticky": sticky }]
        }),
    );
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(tool_json(&response)["error"]["kind"], "validation");

    let mut other_agent = sticky;
    other_agent["id"] = json!("other-agent");
    other_agent["author"] = json!({ "who": "agent", "name": "someone-else" });
    let other = call(
        &mut stdin,
        &mut reader,
        4,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{ "op": "add_sticky", "sticky": other_agent }]
        }),
    );
    assert_eq!(other["result"]["isError"], true, "{other}");
    assert_eq!(tool_json(&other)["error"]["kind"], "validation");

    let patched = call(
        &mut stdin,
        &mut reader,
        5,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "set_sticky", "sticky_id": "sticky-2",
                "patch": { "author": { "who": "human" } }
            }]
        }),
    );
    assert_eq!(patched["result"]["isError"], true, "{patched}");
    assert_eq!(tool_json(&patched)["error"]["kind"], "validation");
    finish(&mut child);
}

#[test]
fn mcp_apply_cannot_forge_sticky_answers_or_restores() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let version = current_version(&mut stdin, &mut reader, 2);
    let human_answer = sticky("answer-human", json!({ "who": "human" }), "answer");

    assert_validation(call(
        &mut stdin,
        &mut reader,
        3,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "resolve_sticky", "sticky_id": "sticky-1", "answer": human_answer
            }]
        }),
    ));

    let own_sticky = sticky(
        "new-owned",
        json!({ "who": "agent", "name": "mcp-test" }),
        "note",
    );
    let mut forged_restore = own_sticky.clone();
    forged_restore["author"] = json!({ "who": "human" });
    assert_validation(call(
        &mut stdin,
        &mut reader,
        4,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [
                { "op": "add_sticky", "sticky": own_sticky },
                { "op": "restore_sticky", "sticky": forged_restore }
            ]
        }),
    ));

    let foreign_restore = sticky(
        "sticky-2",
        json!({ "who": "agent", "name": "someone-else" }),
        "question",
    );
    assert_validation(call(
        &mut stdin,
        &mut reader,
        5,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{ "op": "restore_sticky", "sticky": foreign_restore }]
        }),
    ));

    let relabelled_restore = sticky(
        "sticky-1",
        json!({ "who": "agent", "name": "mcp-test" }),
        "question",
    );
    assert_validation(call(
        &mut stdin,
        &mut reader,
        50,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{ "op": "restore_sticky", "sticky": relabelled_restore }]
        }),
    ));

    let nested_answer = sticky("nested-answer", json!({ "who": "human" }), "answer");
    assert_validation(call(
        &mut stdin,
        &mut reader,
        6,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "batch", "ops": [{
                    "op": "resolve_sticky", "sticky_id": "sticky-1", "answer": nested_answer
                }]
            }]
        }),
    ));

    let nested_own = sticky(
        "nested-owned",
        json!({ "who": "agent", "name": "mcp-test" }),
        "note",
    );
    let mut nested_forged_restore = nested_own.clone();
    nested_forged_restore["author"] = json!({ "who": "human" });
    assert_validation(call(
        &mut stdin,
        &mut reader,
        7,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "batch", "ops": [
                    { "op": "add_sticky", "sticky": nested_own },
                    { "op": "restore_sticky", "sticky": nested_forged_restore }
                ]
            }]
        }),
    ));
    finish(&mut child);
}

#[test]
fn mcp_apply_allows_an_agent_to_undo_its_human_sticky_edit() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let version = current_version(&mut stdin, &mut reader, 2);
    let changed = call(
        &mut stdin,
        &mut reader,
        3,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "set_sticky", "sticky_id": "sticky-1",
                "patch": { "text": "Agent edit" }
            }]
        }),
    );
    assert_ne!(changed["result"]["isError"], true, "{changed}");
    let changed = tool_json(&changed);
    let undone = call(
        &mut stdin,
        &mut reader,
        4,
        "apply",
        json!({
            "project": "fixture", "base_version": changed["version"],
            "ops": changed["inverses"]
        }),
    );
    assert_ne!(undone["result"]["isError"], true, "{undone}");
    finish(&mut child);
}

#[test]
fn mcp_tools_list_publishes_layer_wire_schema_and_pin_grammar() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let tools = request(
        &mut stdin,
        &mut reader,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
    );
    let apply = tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .find(|tool| tool["name"] == "apply")
        .expect("apply tool");
    let definitions = apply["inputSchema"]["$defs"]
        .as_object()
        .expect("apply schema definitions");
    assert!(
        !definitions.contains_key("Layer"),
        "hand-written Layer must not leak its struct schema: {definitions:?}"
    );
    let layer_schemas = definitions
        .keys()
        .filter(|name| name.as_str() == "LayerWireSchema")
        .count();
    assert_eq!(layer_schemas, 1, "{definitions:?}");
    let layer = &definitions["LayerWireSchema"];
    assert!(layer["properties"].get("type").is_some(), "{layer}");
    let required = layer["required"].as_array().expect("layer required fields");
    assert!(!required.iter().any(|field| field == "kind"), "{layer}");
    assert!(!required.iter().any(|field| field == "extra"), "{layer}");
    assert!(
        serde_json::to_string(&tools)
            .expect("serialize tools list")
            .contains("keyframe:S/T/K"),
        "{tools}"
    );

    let version = current_version(&mut stdin, &mut reader, 3);
    let added = call(
        &mut stdin,
        &mut reader,
        4,
        "apply",
        json!({
            "project": "fixture", "base_version": version,
            "ops": [{
                "op": "add_keyframe", "scene_id": "a", "take_id": "t1", "index": 2,
                "keyframe": {
                    "id": "wire-keyframe", "time": 1.5, "title": "Wire", "direction": "Hold",
                    "background": "#111111", "layers": [{
                        "id": "wire-layer", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0,
                        "hidden": false, "label": "Wire", "type": "solid", "fill": "#ffffff"
                    }], "strokes": [], "review_status": "unreviewed"
                }
            }]
        }),
    );
    assert_ne!(added["result"]["isError"], true, "{added}");
    finish(&mut child);
}

#[test]
fn mcp_read_results_carry_version_and_history_is_compact() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let base = current_version(&mut stdin, &mut reader, 2);

    let stickies = tool_json(&call(
        &mut stdin,
        &mut reader,
        3,
        "stickies",
        json!({ "project": "fixture" }),
    ));
    assert_eq!(stickies["version"], base);
    assert!(stickies["stickies"].is_array(), "{stickies}");

    let frame = tool_json(&call(
        &mut stdin,
        &mut reader,
        4,
        "frame_image",
        json!({ "project": "fixture", "scene": "a", "take": "t1", "keyframe": "k1", "width": 16 }),
    ));
    assert_eq!(frame["version"], base);

    let changed = call(
        &mut stdin,
        &mut reader,
        5,
        "apply",
        json!({
            "project": "fixture", "base_version": base,
            "ops": [{ "op": "set_project_title", "title": "Compact" }]
        }),
    );
    assert_ne!(changed["result"]["isError"], true, "{changed}");
    let history = tool_json(&call(
        &mut stdin,
        &mut reader,
        6,
        "history",
        json!({ "project": "fixture", "limit": 1 }),
    ));
    assert_eq!(history[0]["ops"][0]["kind"], "set_project_title");
    assert!(history[0]["ops"][0]["footprints"].is_array(), "{history}");
    assert!(history[0].get("inverses").is_none(), "{history}");

    let full = tool_json(&call(
        &mut stdin,
        &mut reader,
        7,
        "history",
        json!({ "project": "fixture", "limit": 1, "full": true }),
    ));
    assert!(full[0]["inverses"].is_array(), "{full}");
    finish(&mut child);
}

#[test]
fn mcp_all_tools_accept_valid_arguments() {
    let (workspace, _project) = workspace();
    let (mut child, mut stdin, mut reader) = start_mcp(workspace.path());
    let mut id = 2;
    let read_calls = [
        ("list_projects", json!({})),
        ("describe_project", json!({ "project": "fixture" })),
        (
            "describe_cut",
            json!({ "project": "fixture", "cut": "final" }),
        ),
        (
            "describe_scene",
            json!({ "project": "fixture", "scene": "a" }),
        ),
        (
            "describe_frame",
            json!({ "project": "fixture", "scene": "a", "take": "t1", "keyframe": "k1" }),
        ),
        (
            "frame_image",
            json!({ "project": "fixture", "scene": "a", "take": "t1", "keyframe": "k1" }),
        ),
        ("stickies", json!({ "project": "fixture" })),
        ("history", json!({ "project": "fixture" })),
    ];
    for (name, arguments) in read_calls {
        let response = call(&mut stdin, &mut reader, id, name, arguments);
        assert_ne!(response["result"]["isError"], true, "{name}: {response}");
        if name == "frame_image" {
            let image = tool_json(&response);
            assert!(
                image["path"]
                    .as_str()
                    .expect("snapshot path")
                    .contains(".cache/snapshots")
            );
        }
        id += 1;
    }

    let write_calls = [
        (
            "apply",
            json!({ "ops": [{ "op": "set_project_title", "title": "Renamed" }] }),
        ),
        (
            "resequence",
            json!({ "cut": "final", "occurrences": ["occ-2", "occ-1", "occ-3"] }),
        ),
        (
            "swap_take",
            json!({ "cut": "final", "occurrence": "occ-1", "take": "t2" }),
        ),
        (
            "insert_scene_after",
            json!({ "cut": "final", "after": "start", "scene": "a", "take": "t1" }),
        ),
        (
            "remove_occurrence",
            json!({ "cut": "final", "occurrence": "occ-3" }),
        ),
        (
            "branch_cut",
            json!({ "from": "final", "id": "branch", "name": "Branch" }),
        ),
        (
            "set_text",
            json!({ "scene": "a", "take": "t1", "field": "voice", "value": "Line" }),
        ),
        (
            "set_layer",
            json!({ "scene": "a", "take": "t1", "keyframe": "k1", "layer": "text", "patch": { "label": "Caption 2" } }),
        ),
        (
            "add_layer",
            json!({ "scene": "a", "take": "t1", "keyframe": "k1", "index": 0, "layer": { "id": "extra", "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0, "hidden": false, "label": "Extra", "type": "solid", "fill": "#ffffff" } }),
        ),
        (
            "remove_layer",
            json!({ "scene": "a", "take": "t1", "keyframe": "k1", "layer": "image" }),
        ),
        (
            "duplicate_take",
            json!({ "scene": "a", "take": "t1", "id": "copy", "name": "Copy" }),
        ),
        ("add_sticky", json!({ "text": "Question" })),
        ("resolve_sticky", json!({ "id": "sticky-1" })),
    ];
    for (name, mut arguments) in write_calls {
        let version = current_version(&mut stdin, &mut reader, id);
        id += 1;
        let object = arguments.as_object_mut().expect("write arguments object");
        object.insert("project".into(), json!("fixture"));
        object.insert("base_version".into(), json!(version));
        let response = call(&mut stdin, &mut reader, id, name, arguments);
        assert_ne!(response["result"]["isError"], true, "{name}: {response}");
        let record = tool_json(&response);
        assert!(record["version"].is_string(), "{name}: {record}");
        id += 1;
    }

    finish(&mut child);
}
