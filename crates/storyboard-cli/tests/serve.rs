//! `storyboard serve`: the workbench server. Spec: wiki/product-spec/stories/S9-workbench.md
//! Each test starts the real binary on a free loopback port and talks raw HTTP to it.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use assert_cmd::cargo::CommandCargoExt;
use serde_json::{Value, json};
use tempfile::TempDir;

struct Served {
    child: Child,
    port: u16,
    _workspace: TempDir,
    project: PathBuf,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn storyboard() -> Command {
    Command::cargo_bin("storyboard").expect("storyboard binary")
}

fn cli(args: &[&str]) -> Value {
    let output = storyboard()
        .args(args)
        .env("NB_AUTHOR", "agent:test")
        .output()
        .expect("run storyboard");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

fn version(project: &Path) -> String {
    cli(&["show", project.to_str().expect("UTF-8")])["version"]
        .as_str()
        .expect("version")
        .to_string()
}

/// A workspace with one project, one scene and two shots, served on a free port.
fn serve() -> Served {
    let workspace = TempDir::new().expect("workspace");
    let project = workspace.path().join("night");
    let dir = project.to_str().expect("UTF-8");
    cli(&["new", dir, "--title", "Night"]);
    cli(&[
        "add-scene",
        dir,
        "--base-version",
        &version(&project),
        "--title",
        "Platform",
    ]);
    for title in ["Arrival", "Departure"] {
        cli(&[
            "add-shot",
            dir,
            "--base-version",
            &version(&project),
            "--scene",
            "scene-1",
            "--title",
            title,
        ]);
    }
    let mut child = storyboard()
        .args([
            "serve",
            workspace.path().to_str().expect("UTF-8"),
            "--port",
            "0",
            "--no-open",
        ])
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("start serve");
    let stderr = child.stderr.take().expect("stderr");
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });
    let line = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("serve announces its URL");
    let port = line
        .split("http://127.0.0.1:")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("no port in {line:?}"));
    Served {
        child,
        port,
        _workspace: workspace,
        project,
    }
}

/// One HTTP/1.1 request with `Connection: close`; returns status, headers and body.
fn request(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("timeout");
    let payload = body.map(Value::to_string).unwrap_or_default();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Host"))
    {
        head.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).expect("write head");
    stream.write_all(payload.as_bytes()).expect("write body");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("header end");
    let header_text = String::from_utf8_lossy(&raw[..split]).to_string();
    let status = header_text
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("status");
    let mut body = raw[split + 4..].to_vec();
    if header_text
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        body = dechunk(&body);
    }
    (status, header_text, body)
}

fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .expect("chunk size");
        let size = usize::from_str_radix(String::from_utf8_lossy(&body[..line_end]).trim(), 16)
            .expect("hex size");
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&body[line_end + 2..line_end + 2 + size]);
        body = &body[line_end + 2 + size + 2..];
    }
}

fn get_json(port: u16, path: &str) -> (u16, Value) {
    let (status, _, body) = request(port, "GET", path, &[], None);
    (status, serde_json::from_slice(&body).expect("JSON body"))
}

fn post_json(port: u16, path: &str, body: &Value) -> (u16, Value) {
    let (status, _, body) = request(port, "POST", path, &[], Some(body));
    (status, serde_json::from_slice(&body).expect("JSON body"))
}

#[test]
fn serve_page_and_assets_are_embedded() {
    let served = serve();
    for (path, kind) in [
        ("/", "text/html"),
        ("/js/main.js", "text/javascript"),
        ("/js/core/registry.js", "text/javascript"),
        ("/css/tokens.css", "text/css"),
    ] {
        let (status, headers, body) = request(served.port, "GET", path, &[], None);
        assert_eq!(status, 200, "{path}");
        assert!(
            headers.to_ascii_lowercase().contains(kind),
            "{path}: {headers}"
        );
        assert!(!body.is_empty(), "{path} is empty");
    }
}

#[test]
fn serve_refuses_foreign_hosts_and_origins() {
    let served = serve();
    let (status, _, _) = request(
        served.port,
        "GET",
        "/api/workspace",
        &[("Host", "evil.example")],
        None,
    );
    assert_eq!(status, 403);
    let body = json!({"project": "night", "base_version": version(&served.project), "ops": []});
    let (status, _, _) = request(
        served.port,
        "POST",
        "/api/commit",
        &[("Origin", "http://evil.example")],
        Some(&body),
    );
    assert_eq!(status, 403);
}

#[test]
fn serve_lists_the_workspace_and_reads_a_project() {
    let served = serve();
    let (status, index) = get_json(served.port, "/api/workspace");
    assert_eq!(status, 200);
    assert_eq!(index["projects"][0]["project"], "night");
    assert_eq!(index["projects"][0]["shot_count"], 2);
    let (status, project) = get_json(served.port, "/api/project?project=night");
    assert_eq!(status, 200);
    assert_eq!(project["version"], version(&served.project));
    let order: Vec<_> = project["sequence"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["shot"].clone())
        .collect();
    assert_eq!(order, [json!("shot-1"), json!("shot-2")]);
    let (status, error) = get_json(served.port, "/api/project?project=..%2F..");
    assert_eq!(status, 400, "{error}");
}

#[test]
fn serve_commits_as_human_through_validated_ops() {
    let served = serve();
    let base = version(&served.project);
    let reorder = json!({"project": "night", "base_version": base, "ops": [
        {"batch": {"ops": [{"move_shot": {"shot": "shot-2", "index": 0}}, {"move_node": {"node": "shot:shot-2", "position": {"x": 10, "y": 20}}}]}}
    ]});
    let (status, result) = post_json(served.port, "/api/commit", &reorder);
    assert_eq!(status, 200, "{result}");
    assert_eq!(result["document"]["scenes"][0]["shots"][0]["id"], "shot-2");
    assert_eq!(
        result["document"]["layout"]["positions"]["shot:shot-2"],
        json!({"x": 10.0, "y": 20.0})
    );
    let history = cli(&["history", served.project.to_str().expect("UTF-8")]);
    assert_eq!(history["history"][0]["author"], "human", "{history}");

    let invalid = json!({"project": "night", "base_version": result["version"], "ops": [{"update_shot": {"shot": "shot-1", "patch": {"bogus": 1}}}]});
    let (status, error) = post_json(served.port, "/api/commit", &invalid);
    assert_eq!(status, 400);
    assert!(
        error["error"]["valid"]
            .as_array()
            .expect("valid")
            .contains(&json!("title")),
        "{error}"
    );

    let spoof = json!({"project": "night", "base_version": result["version"], "ops": [{"add_sticky": {"text": "hi", "kind": "note", "author": {"agent": {"name": "x"}}, "pin": "none", "created": "2026-11-08T00:00:00Z"}}]});
    let (status, error) = post_json(served.port, "/api/commit", &spoof);
    assert_eq!(status, 400);
    assert_eq!(error["error"]["kind"], "authorship");

    let (status, undone) = post_json(
        served.port,
        "/api/undo",
        &json!({"project": "night", "base_version": result["version"]}),
    );
    assert_eq!(status, 200, "{undone}");
    assert_eq!(undone["document"]["scenes"][0]["shots"][0]["id"], "shot-1");
}

#[test]
fn serve_reports_an_overlapping_stale_write_as_a_conflict() {
    let served = serve();
    let stale = version(&served.project);
    let dir = served.project.to_str().expect("UTF-8");
    cli(&[
        "set-shot",
        dir,
        "--base-version",
        &stale,
        "--shot",
        "shot-1",
        "--action",
        "agent first",
    ]);
    let mine = json!({"project": "night", "base_version": stale, "ops": [{"update_shot": {"shot": "shot-1", "patch": {"action": "person second"}}}]});
    let (status, error) = post_json(served.port, "/api/commit", &mine);
    assert_eq!(status, 409, "{error}");
    assert_eq!(error["error"]["kind"], "conflict");
    assert_eq!(
        error["error"]["issues"][0]["current_version"],
        version(&served.project)
    );
}

#[test]
fn serve_renders_panels_and_reuses_the_render() {
    let served = serve();
    let path = "/api/panel.png?project=night&shot=shot-1&width=240";
    let (status, headers, png) = request(served.port, "GET", path, &[], None);
    assert_eq!(status, 200, "{headers}");
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(
        u32::from_be_bytes(png[16..20].try_into().expect("width")),
        240
    );
    let (_, _, again) = request(served.port, "GET", path, &[], None);
    assert_eq!(png, again);
}

#[test]
fn serve_board_render_changes_when_earlier_shot_duration_changes() {
    let served = serve();
    let path = "/api/panel.png?project=night&shot=shot-2&width=480&mode=board";
    let (status, _, before) = request(served.port, "GET", path, &[], None);
    assert_eq!(status, 200);

    let (status, result) = post_json(
        served.port,
        "/api/commit",
        &json!({"project": "night", "base_version": version(&served.project), "ops": [
            {"update_shot": {"shot": "shot-1", "patch": {"duration": 8.0}}}
        ]}),
    );
    assert_eq!(status, 200, "{result}");
    let (status, _, after) = request(served.port, "GET", path, &[], None);
    assert_eq!(status, 200);
    assert!(
        before != after,
        "board caption must show the new start frame"
    );
}

#[test]
fn serve_panel_urls_are_not_browser_immutable() {
    let served = serve();
    let (status, headers, _) = request(
        served.port,
        "GET",
        "/api/panel.png?project=night&shot=shot-1&width=240",
        &[],
        None,
    );
    assert_eq!(status, 200);
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "the same URL can render new content after a commit: {headers}"
    );
}

#[test]
fn serve_pushes_an_agent_cli_write_to_the_page_within_two_seconds() {
    let served = serve();
    let mut stream = TcpStream::connect(("127.0.0.1", served.port)).expect("connect");
    write!(
        stream,
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        served.port
    )
    .expect("subscribe");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while !line.starts_with(": connected") {
        line.clear();
        reader.read_line(&mut line).expect("stream opens");
    }
    // The watcher is armed when the stream opens; give it a moment to register its watches.
    thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let dir = served.project.to_str().expect("UTF-8");
    cli(&[
        "set-shot",
        dir,
        "--base-version",
        &version(&served.project),
        "--shot",
        "shot-2",
        "--action",
        "from the agent",
    ]);
    let expected = version(&served.project);
    loop {
        line.clear();
        reader
            .read_line(&mut line)
            .expect("event arrives before the read timeout");
        if let Some(data) = line.strip_prefix("data: ") {
            let event: Value = serde_json::from_str(data.trim()).expect("event JSON");
            if event["version"] == expected.as_str() {
                assert_eq!(event["project"], "night");
                assert_eq!(event["author"], "agent:test");
                break;
            }
        }
    }
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "took {:?}",
        started.elapsed()
    );
}
