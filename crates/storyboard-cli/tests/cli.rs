use std::fs;
use std::path::Path;
use std::process::{Command as ProcessCommand, Stdio};

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::{Value, json};
use storyboard_core::{Author, Footprint, Op};
use storyboard_store::{CommitError, CommitRecord, StoreError};
use tempfile::TempDir;

const FIXTURE: &[u8] = include_bytes!("../../storyboard-core/tests/fixtures/small.json");

fn project() -> TempDir {
    let temp = TempDir::new().expect("temporary project directory");
    fs::write(temp.path().join("project.json"), FIXTURE).expect("fixture project");
    temp
}

fn command() -> Command {
    Command::cargo_bin("storyboard").expect("storyboard binary")
}

fn json_stdout(mut command: Command) -> Value {
    let output = command.output().expect("run storyboard");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON stdout")
}

fn describe_project(dir: &Path) -> Value {
    let mut command = command();
    command.args(["describe-project", dir.to_str().expect("UTF-8 temp path")]);
    json_stdout(command)
}

fn version(dir: &Path) -> String {
    describe_project(dir)["version"]
        .as_str()
        .expect("describe version")
        .to_owned()
}

#[test]
fn cli_new_creates_project() {
    let temp = TempDir::new().expect("temporary workspace");
    let dir = temp.path().join("new-project");
    let mut cli = command();
    cli.args([
        "new",
        dir.to_str().expect("UTF-8 project path"),
        "--title",
        "New project",
    ]);
    let created = json_stdout(cli);
    assert!(created["version"].is_string());
    assert_eq!(describe_project(&dir)["title"], "New project");
}

#[test]
fn cli_describe_frame_json() {
    let temp = project();
    let mut cli = command();
    cli.args([
        "describe-frame",
        temp.path().to_str().expect("UTF-8 project path"),
        "a",
        "t1",
        "k1",
    ]);
    let frame = json_stdout(cli);
    assert_eq!(frame["layers"].as_array().expect("layers").len(), 3);
    assert_eq!(
        frame["stickies"]["keyframe"]
            .as_array()
            .expect("keyframe stickies")
            .len(),
        1
    );
    assert_eq!(frame["keyframe"]["direction"], "Hold");
    assert!(frame["version"].is_string());
}

#[test]
fn cli_apply_set_layer() {
    let temp = project();
    let base = version(temp.path());
    let mut cli = command();
    cli.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--ops-json",
        r#"[{"op":"set_layer","scene_id":"a","take_id":"t1","keyframe_id":"k1","layer_id":"text","patch":{"text":"Hi"}}]"#,
    ]);
    let record = json_stdout(cli);
    assert_ne!(record["version"], base);

    let mut describe = command();
    describe.args([
        "describe-frame",
        temp.path().to_str().expect("UTF-8 project path"),
        "a",
        "t1",
        "k1",
    ]);
    let frame = json_stdout(describe);
    assert_eq!(frame["layers"][1]["text"], "Hi");
}

#[test]
fn cli_resequence() {
    let temp = project();
    let base = version(temp.path());
    let mut cli = command();
    cli.args([
        "resequence",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--cut",
        "final",
        "occ-2",
        "occ-1",
        "occ-3",
    ]);
    json_stdout(cli);

    let mut describe = command();
    describe.args([
        "describe-cut",
        temp.path().to_str().expect("UTF-8 project path"),
    ]);
    assert_eq!(json_stdout(describe)["items"][0]["scene_id"], "b");
}

#[test]
fn cli_stale_base_conflict_exit_3() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut first = command();
    first.args([
        "set-text", dir, "--base", &base, "--scene", "a", "--take", "t1", "--field", "voice",
        "--value", "first",
    ]);
    json_stdout(first);

    let mut second = command();
    second.args([
        "set-text", dir, "--base", &base, "--scene", "a", "--take", "t1", "--field", "voice",
        "--value", "second",
    ]);
    second
        .assert()
        .code(3)
        .stderr(predicate::str::contains("\"current_version\""))
        .stderr(predicate::str::contains("\"intervening\""))
        .stderr(predicate::str::contains("\"overlapping\""));
}

#[test]
fn cli_sticky_add_as_agent() {
    let temp = project();
    let base = version(temp.path());
    let mut add = command();
    add.args([
        "--author",
        "agent:codex",
        "sticky",
        "add",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--text",
        "Agent note",
    ]);
    json_stdout(add);

    let mut list = command();
    list.args([
        "stickies",
        temp.path().to_str().expect("UTF-8 project path"),
        "--unresolved",
    ]);
    let stickies = json_stdout(list);
    assert!(
        stickies["stickies"]
            .as_array()
            .expect("sticky array")
            .iter()
            .any(|sticky| {
                sticky["text"] == "Agent note"
                    && sticky["author"] == json!({ "who": "agent", "name": "codex" })
            })
    );
}

#[test]
fn cli_history_lists_author() {
    let temp = project();
    let base = version(temp.path());
    let mut edit = command();
    edit.args([
        "--author",
        "agent:codex",
        "set-text",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "voice",
        "--value",
        "line",
    ]);
    json_stdout(edit);

    let mut history = command();
    history.args(["history", temp.path().to_str().expect("UTF-8 project path")]);
    assert_eq!(
        json_stdout(history)[0]["author"],
        json!({ "who": "agent", "name": "codex" })
    );
}

#[test]
fn cli_history_defaults_to_compact_remove_scene_summary() {
    let temp = project();
    let mut fixture: Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    let mut scene = fixture["scenes"][0].take();
    scene["id"] = json!("history-only");
    let add_ops = json!([{
        "op": "add_scene", "scene": scene, "position": null, "index": null
    }]);
    let base = version(temp.path());
    let mut add = command();
    add.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--ops-json",
        &add_ops.to_string(),
    ]);
    json_stdout(add);

    let base = version(temp.path());
    let mut remove = command();
    remove.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--ops-json",
        r#"[{"op":"remove_scene","scene_id":"history-only"}]"#,
    ]);
    json_stdout(remove);

    let mut compact = command();
    compact.args([
        "history",
        temp.path().to_str().expect("UTF-8 project path"),
        "-n",
        "1",
    ]);
    let compact = json_stdout(compact);
    let encoded = serde_json::to_vec(&compact).expect("compact history JSON");
    assert!(
        encoded.len() < 1024,
        "compact history was {} bytes",
        encoded.len()
    );
    assert_eq!(compact[0]["ops"][0]["kind"], "remove_scene");
    assert!(compact[0]["ops"][0]["footprints"].is_array());
    assert!(compact[0].get("inverses").is_none(), "{compact}");

    let mut full = command();
    full.args([
        "history",
        temp.path().to_str().expect("UTF-8 project path"),
        "-n",
        "1",
        "--full",
    ]);
    assert!(json_stdout(full)[0]["inverses"].is_array());
}

#[test]
fn cli_swap_take() {
    let temp = project();
    let base = version(temp.path());
    let mut swap = command();
    swap.args([
        "swap-take",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--cut",
        "final",
        "--occurrence",
        "occ-1",
        "--take",
        "t2",
    ]);
    json_stdout(swap);

    let mut describe = command();
    describe.args([
        "describe-cut",
        temp.path().to_str().expect("UTF-8 project path"),
    ]);
    assert_eq!(json_stdout(describe)["items"][0]["take_id"], "t2");
}

#[test]
fn cli_branch_cut() {
    let temp = project();
    let base = version(temp.path());
    let mut branch = command();
    branch.args([
        "branch-cut",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--from",
        "alt",
        "--id",
        "branch",
        "--name",
        "Branch",
    ]);
    json_stdout(branch);

    let project_info = describe_project(temp.path());
    let cut = project_info["cuts"]
        .as_array()
        .expect("cuts")
        .iter()
        .find(|cut| cut["id"] == "branch")
        .expect("branch cut");
    assert_eq!(cut["name"], "Branch");
    assert_eq!(cut["items"], 2);

    let stored: Value = serde_json::from_slice(
        &fs::read(temp.path().join("project.json")).expect("stored project"),
    )
    .expect("stored project JSON");
    let items = stored["cuts"]
        .as_array()
        .expect("stored cuts")
        .iter()
        .find(|cut| cut["id"] == "branch")
        .expect("stored branch cut")["items"]
        .as_array()
        .expect("stored branch items");
    assert!(
        items
            .iter()
            .all(|item| { !matches!(item["id"].as_str(), Some("occ-alt-1" | "occ-alt-2")) })
    );
    assert!(
        items
            .iter()
            .all(|item| { item["id"].as_str().is_some_and(|id| id.starts_with("occ-")) })
    );
    assert_eq!(stored["layout"]["positions"]["branch"]["x"], 900.0);
    assert_eq!(stored["layout"]["positions"]["branch"]["y"], 0.0);

    let fallback = project();
    let mut source: Value = serde_json::from_slice(
        &fs::read(fallback.path().join("project.json")).expect("fallback project"),
    )
    .expect("fallback project JSON");
    source["layout"]["positions"]
        .as_object_mut()
        .expect("layout positions")
        .remove("alt");
    fs::write(
        fallback.path().join("project.json"),
        serde_json::to_vec(&source).expect("encode fallback project"),
    )
    .expect("write fallback project");
    let fallback_base = version(fallback.path());
    let mut fallback_branch = command();
    fallback_branch.args([
        "branch-cut",
        fallback
            .path()
            .to_str()
            .expect("UTF-8 fallback project path"),
        "--base",
        &fallback_base,
        "--from",
        "alt",
        "--id",
        "branch-fallback",
        "--name",
        "Branch fallback",
    ]);
    json_stdout(fallback_branch);
    let fallback_project: Value = serde_json::from_slice(
        &fs::read(fallback.path().join("project.json")).expect("stored fallback project"),
    )
    .expect("stored fallback project JSON");
    assert_eq!(
        fallback_project["layout"]["positions"]["branch-fallback"]["x"],
        300.0
    );
    assert_eq!(
        fallback_project["layout"]["positions"]["branch-fallback"]["y"],
        0.0
    );
}

#[test]
fn cli_insert_scene_after() {
    let temp = project();
    let base = version(temp.path());
    let mut insert = command();
    insert.args([
        "insert-scene-after",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--cut",
        "final",
        "--after",
        "occ-1",
        "--scene",
        "c",
        "--take",
        "t1",
    ]);
    json_stdout(insert);

    let mut describe = command();
    describe.args([
        "describe-cut",
        temp.path().to_str().expect("UTF-8 project path"),
    ]);
    let items = json_stdout(describe)["items"]
        .as_array()
        .expect("items")
        .to_owned();
    assert_eq!(items[1]["scene_id"], "c");
}

#[test]
fn cli_list_projects() {
    let workspace = TempDir::new().expect("temporary workspace");
    for name in ["one", "two"] {
        let dir = workspace.path().join(name);
        fs::create_dir(&dir).expect("project directory");
        fs::write(dir.join("project.json"), FIXTURE).expect("fixture project");
    }
    let mut list = command();
    list.args([
        "list-projects",
        workspace.path().to_str().expect("UTF-8 workspace path"),
    ]);
    assert_eq!(json_stdout(list).as_array().expect("project list").len(), 2);
}

#[test]
fn cli_apply_empty_ops_exits_1() {
    let temp = project();
    let base = version(temp.path());
    let mut apply = command();
    apply.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--ops-json",
        "[]",
    ]);
    apply
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"kind\":\"empty_commit\""));
}

#[test]
fn ops_api_landed_without_log_maps_to_exit_4() {
    let record = CommitRecord {
        version: "new".into(),
        parent: "old".into(),
        at: "0".into(),
        author: Author::Human,
        ops: Vec::new(),
        inverses: Vec::new(),
        rebased: false,
    };
    let error = CommitError::LandedWithoutLog {
        record,
        error: StoreError::Locked,
    };
    let mapped = storyboard_cli::ops_api::map_commit_error(&error);
    assert_eq!(mapped.exit_code, 4);
    assert_eq!(mapped.body["error"]["kind"], "landed_without_log");
    assert_eq!(mapped.body["error"]["retry"], false);
    assert_eq!(mapped.body["record"]["version"], "new");
}

#[test]
fn ops_api_conflict_uses_compact_intervening_records() {
    let record = CommitRecord {
        version: "new".into(),
        parent: "old".into(),
        at: "0".into(),
        author: Author::Human,
        ops: vec![Op::SetProjectTitle {
            title: "Changed".into(),
        }],
        inverses: vec![Op::SetProjectTitle {
            title: "Original".into(),
        }],
        rebased: false,
    };
    let error = CommitError::Conflict {
        current_version: "new".into(),
        intervening: vec![record],
        overlapping: vec![Footprint("project/title".into())],
    };
    let mapped = storyboard_cli::ops_api::map_commit_error(&error);
    assert_eq!(mapped.exit_code, 3);
    assert_eq!(mapped.body["error"]["current_version"], "new");
    assert_eq!(mapped.body["error"]["overlapping"][0], "project/title");
    assert_eq!(
        mapped.body["error"]["intervening"][0]["ops"][0]["kind"],
        "set_project_title"
    );
    assert!(
        mapped.body["error"]["intervening"][0]
            .get("inverses")
            .is_none()
    );
}

#[test]
fn cli_stale_insert_after_removed_occurrence_exits_3() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut remove = command();
    remove.args([
        "remove-occurrence",
        dir,
        "--base",
        &base,
        "--cut",
        "final",
        "--occurrence",
        "occ-1",
    ]);
    json_stdout(remove);

    let mut insert = command();
    insert.args([
        "insert-scene-after",
        dir,
        "--base",
        &base,
        "--cut",
        "final",
        "--after",
        "occ-1",
        "--scene",
        "c",
        "--take",
        "t1",
    ]);
    insert
        .assert()
        .code(3)
        .stderr(predicate::str::contains("\"kind\":\"conflict\""))
        .stderr(predicate::str::contains("\"current_version\""))
        .stderr(predicate::str::contains("\"intervening\""));
}

#[test]
fn cli_stale_branch_cut_of_removed_cut_exits_3() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut remove_occurrence = command();
    remove_occurrence.args([
        "remove-occurrence",
        dir,
        "--base",
        &base,
        "--cut",
        "final",
        "--occurrence",
        "occ-3",
    ]);
    json_stdout(remove_occurrence);
    let mut remove = command();
    remove.args([
        "apply",
        dir,
        "--base",
        &version(temp.path()),
        "--ops-json",
        r#"[{"op":"remove_cut","cut_id":"alt"}]"#,
    ]);
    json_stdout(remove);

    let mut branch = command();
    branch.args([
        "branch-cut",
        dir,
        "--base",
        &base,
        "--from",
        "alt",
        "--id",
        "alt-branch",
        "--name",
        "Alt branch",
    ]);
    branch
        .assert()
        .code(3)
        .stderr(predicate::str::contains("\"kind\":\"conflict\""))
        .stderr(predicate::str::contains("\"current_version\""))
        .stderr(predicate::str::contains("\"intervening\""));
}

#[test]
fn cli_author_after_subcommand() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut text = command();
    text.args([
        "set-text",
        dir,
        "--base",
        &base,
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "voice",
        "--value",
        "late author",
        "--author",
        "agent:late",
    ]);
    json_stdout(text);

    let next = version(temp.path());
    let mut sticky = command();
    sticky.args([
        "sticky",
        "add",
        dir,
        "--base",
        &next,
        "--text",
        "late sticky",
        "--author",
        "agent:late",
    ]);
    json_stdout(sticky);

    let mut list = command();
    list.args(["stickies", dir, "--author", "agent:late"]);
    assert_eq!(
        json_stdout(list)["stickies"]
            .as_array()
            .expect("stickies")
            .len(),
        1
    );
    let mut history = command();
    history.args(["history", dir]);
    assert!(
        json_stdout(history)
            .as_array()
            .expect("history")
            .iter()
            .take(2)
            .all(|record| record["author"] == json!({ "who": "agent", "name": "late" }))
    );
}

#[test]
fn cli_subcommand_author_overrides_invalid_prefix_author() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut text = command();
    text.args([
        "--author",
        "bogus",
        "set-text",
        dir,
        "--base",
        &base,
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "voice",
        "--value",
        "prefix ignored",
        "--author",
        "human",
    ]);
    json_stdout(text);

    let mut history = command();
    history.args(["history", dir]);
    assert_eq!(json_stdout(history)[0]["author"], json!({ "who": "human" }));
}

#[test]
fn cli_values_starting_with_hyphen() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut text = command();
    text.args([
        "set-text",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "voice",
        "--value",
        "- well, no",
    ]);
    json_stdout(text);

    let mut number = command();
    number.args([
        "set-text",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "action",
        "--value",
        "-5",
    ]);
    json_stdout(number);

    let mut sticky = command();
    sticky.args([
        "sticky",
        "add",
        dir,
        "--base",
        &version(temp.path()),
        "--text",
        "- question",
        "--x",
        "-50",
        "--y",
        "-10",
    ]);
    json_stdout(sticky);

    let mut answer = command();
    answer.args([
        "sticky",
        "resolve",
        dir,
        "--base",
        &version(temp.path()),
        "sticky-2",
        "--answer",
        "- answer",
    ]);
    json_stdout(answer);

    let mut frame = command();
    frame.args(["describe-frame", dir, "a", "t1", "k1"]);
    let frame = json_stdout(frame);
    assert_eq!(frame["take"]["text"]["voice"], "- well, no");
    assert_eq!(frame["take"]["text"]["action"], "-5");

    let stored: Value = serde_json::from_slice(
        &fs::read(temp.path().join("project.json")).expect("stored project"),
    )
    .expect("stored project JSON");
    let question = stored["stickies"]
        .as_array()
        .expect("stickies")
        .iter()
        .find(|sticky| sticky["text"] == "- question")
        .expect("hyphen-prefixed question");
    assert_eq!(question["x"], -50.0);
    assert_eq!(question["y"], -10.0);
    assert!(
        stored["stickies"]
            .as_array()
            .expect("stickies")
            .iter()
            .any(|sticky| sticky["text"] == "- answer")
    );
}

#[test]
fn cli_help_and_version_write_stdout() {
    command()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("JSON command surface"))
        .stderr(predicate::str::is_empty());
    command()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("storyboard"))
        .stderr(predicate::str::is_empty());
    command()
        .args(["set-text", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Set a take text field"));
}

#[test]
fn cli_answer_sticky_keeps_the_question_pin() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut resolve = command();
    resolve.args([
        "sticky",
        "resolve",
        dir,
        "--base",
        &base,
        "sticky-2",
        "--answer",
        "Confirmed",
    ]);
    json_stdout(resolve);

    let mut frame = command();
    frame.args(["describe-frame", dir, "a", "t1", "k1"]);
    let frame = json_stdout(frame);
    assert!(
        frame["stickies"]["keyframe"]
            .as_array()
            .expect("keyframe stickies")
            .iter()
            .any(|sticky| {
                sticky["text"] == "Confirmed"
                    && sticky["pinned_to"]
                        == json!({ "to": "keyframe", "scene": "a", "take": "t1", "id": "k1" })
            })
    );
}

#[test]
fn cli_stickies_filters_pin_and_resolution() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut unresolved = command();
    unresolved.args(["stickies", dir, "--pin", "keyframe:a/t1/k1", "--unresolved"]);
    assert_eq!(
        json_stdout(unresolved)["stickies"]
            .as_array()
            .expect("unresolved")
            .len(),
        1
    );

    let mut scene = command();
    scene.args(["stickies", dir, "--pin", "scene:a"]);
    assert_eq!(
        json_stdout(scene)["stickies"]
            .as_array()
            .expect("scene pin")
            .len(),
        1
    );

    let mut resolve = command();
    resolve.args([
        "sticky",
        "resolve",
        dir,
        "--base",
        &version(temp.path()),
        "sticky-2",
    ]);
    json_stdout(resolve);

    let mut resolved = command();
    resolved.args(["stickies", dir, "--pin", "keyframe:a/t1/k1", "--resolved"]);
    assert_eq!(
        json_stdout(resolved)["stickies"]
            .as_array()
            .expect("resolved")
            .len(),
        1
    );

    let mut occurrence = command();
    occurrence.args([
        "sticky",
        "add",
        dir,
        "--base",
        &version(temp.path()),
        "--text",
        "Occurrence note",
        "--pin",
        "occurrence:final/occ-1",
    ]);
    json_stdout(occurrence);
    let mut occurrence_filter = command();
    occurrence_filter.args(["stickies", dir, "--pin", "occurrence:final/occ-1"]);
    assert_eq!(
        json_stdout(occurrence_filter)["stickies"]
            .as_array()
            .expect("occurrence pin")
            .len(),
        1
    );

    let mut unpinned = command();
    unpinned.args([
        "sticky",
        "add",
        dir,
        "--base",
        &version(temp.path()),
        "--text",
        "Unpinned note",
        "--pin",
        "none",
    ]);
    json_stdout(unpinned);
    let mut none = command();
    none.args(["stickies", dir, "--pin", "none"]);
    assert_eq!(
        json_stdout(none)["stickies"]
            .as_array()
            .expect("no pin")
            .len(),
        1
    );

    let mut conflicting = command();
    conflicting.args(["stickies", dir, "--unresolved", "--resolved"]);
    conflicting
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"kind\":\"validation\""));
}

#[test]
fn cli_add_layer() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let layer = r##"{"id":"added","x":1.0,"y":2.0,"width":3.0,"height":4.0,"hidden":false,"label":"Added","type":"solid","fill":"#123456"}"##;
    let mut add = command();
    add.args([
        "add-layer",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--keyframe",
        "k1",
        "--index",
        "1",
        "--layer",
        layer,
    ]);
    json_stdout(add);
    let mut frame = command();
    frame.args(["describe-frame", dir, "a", "t1", "k1"]);
    assert_eq!(
        json_stdout(frame)["layers"]
            .as_array()
            .expect("layers")
            .len(),
        4
    );
}

#[test]
fn cli_remove_layer() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut remove = command();
    remove.args([
        "remove-layer",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--keyframe",
        "k1",
        "--layer",
        "text",
    ]);
    json_stdout(remove);
    let mut frame = command();
    frame.args(["describe-frame", dir, "a", "t1", "k1"]);
    assert_eq!(
        json_stdout(frame)["layers"]
            .as_array()
            .expect("layers")
            .len(),
        2
    );
}

#[test]
fn cli_remove_occurrence() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut remove = command();
    remove.args([
        "remove-occurrence",
        dir,
        "--base",
        &version(temp.path()),
        "--cut",
        "final",
        "--occurrence",
        "occ-2",
    ]);
    json_stdout(remove);
    let mut cut = command();
    cut.args(["describe-cut", dir, "--cut", "final"]);
    assert_eq!(
        json_stdout(cut)["items"].as_array().expect("items").len(),
        2
    );
}

#[test]
fn cli_duplicate_take() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut duplicate = command();
    duplicate.args([
        "duplicate-take",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--id",
        "t3",
        "--name",
        "Duplicate",
    ]);
    json_stdout(duplicate);
    let mut scene = command();
    scene.args(["describe-scene", dir, "a"]);
    assert!(
        json_stdout(scene)["takes"]
            .as_array()
            .expect("takes")
            .iter()
            .any(|take| take["id"] == "t3" && take["name"] == "Duplicate")
    );
}

#[test]
fn cli_apply_ops_file_and_missing_path_error() {
    let temp = project();
    let base = version(temp.path());
    let ops = temp.path().join("ops.json");
    fs::write(
        &ops,
        r#"[{"op":"set_take_text","scene_id":"a","take_id":"t1","field":"voice","value":"From file"}]"#,
    )
    .expect("ops file");
    let mut apply = command();
    apply.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &base,
        "--ops",
        ops.to_str().expect("UTF-8 ops path"),
    ]);
    json_stdout(apply);

    let missing = temp.path().join("missing-ops.json");
    let mut absent = command();
    absent.args([
        "apply",
        temp.path().to_str().expect("UTF-8 project path"),
        "--base",
        &version(temp.path()),
        "--ops",
        missing.to_str().expect("UTF-8 missing ops path"),
    ]);
    absent.assert().code(1).stderr(predicate::str::contains(
        missing.to_string_lossy().to_string(),
    ));
}

#[test]
fn cli_describe_scene_and_insert_after_start() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut scene = command();
    scene.args(["describe-scene", dir, "b"]);
    assert_eq!(json_stdout(scene)["title"], "B");

    let mut insert = command();
    insert.args([
        "insert-scene-after",
        dir,
        "--base",
        &version(temp.path()),
        "--cut",
        "final",
        "--after",
        "start",
        "--scene",
        "c",
        "--take",
        "t1",
    ]);
    json_stdout(insert);
    let mut cut = command();
    cut.args(["describe-cut", dir, "--cut", "final"]);
    assert_eq!(json_stdout(cut)["items"][0]["scene_id"], "c");
}

#[test]
fn cli_rebases_nonoverlapping_stale_write() {
    let temp = project();
    let base = version(temp.path());
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut first = command();
    first.args([
        "set-text", dir, "--base", &base, "--scene", "a", "--take", "t1", "--field", "voice",
        "--value", "one",
    ]);
    json_stdout(first);
    let mut second = command();
    second.args([
        "set-text", dir, "--base", &base, "--scene", "a", "--take", "t1", "--field", "action",
        "--value", "two",
    ]);
    assert_eq!(json_stdout(second)["rebased"], true);
}

#[test]
fn cli_errors_are_structured() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut missing = command();
    missing.args(["describe-scene", dir, "missing"]);
    missing
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"kind\":\"not_found\""))
        .stderr(predicate::str::contains("\"id\":\"scene/missing\""));

    let mut invalid = command();
    invalid.args([
        "set-text",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--field",
        "bad",
        "--value",
        "x",
    ]);
    invalid
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"kind\":\"validation\""))
        .stderr(predicate::str::contains("\"issues\""));

    let mut op_missing = command();
    op_missing.args([
        "remove-layer",
        dir,
        "--base",
        &version(temp.path()),
        "--scene",
        "a",
        "--take",
        "t1",
        "--keyframe",
        "k1",
        "--layer",
        "missing",
    ]);
    op_missing
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"kind\":\"not_found\""));
}

#[test]
fn cli_missing_cut_errors_match_op_ids() {
    let temp = project();
    let dir = temp.path().to_str().expect("UTF-8 project path");
    let mut insert = command();
    insert.args([
        "insert-scene-after",
        dir,
        "--base",
        &version(temp.path()),
        "--cut",
        "nope",
        "--after",
        "start",
        "--scene",
        "a",
        "--take",
        "t1",
    ]);
    insert
        .assert()
        .code(1)
        .stderr(predicate::str::contains("\"id\":\"cut/nope\""));

    let mut swap = command();
    swap.args([
        "swap-take",
        dir,
        "--base",
        &version(temp.path()),
        "--cut",
        "nope",
        "--occurrence",
        "occ-1",
        "--take",
        "t1",
    ]);
    swap.assert()
        .code(1)
        .stderr(predicate::str::contains("\"id\":\"cut/nope\""));
}

#[test]
fn cli_history_does_not_parse_broken_project() {
    let temp = TempDir::new().expect("temporary project directory");
    fs::write(temp.path().join("project.json"), b"not JSON").expect("broken project");
    let mut history = command();
    history.args(["history", temp.path().to_str().expect("UTF-8 project path")]);
    assert_eq!(json_stdout(history), json!([]));
}

#[cfg(unix)]
#[test]
fn cli_closed_stdout_pipe_after_write_exits_0() {
    let temp = project();
    let base = version(temp.path());
    let binary = Command::cargo_bin("storyboard").expect("storyboard binary");
    let mut child = ProcessCommand::new(binary.get_program());
    child
        .args([
            "set-text",
            temp.path().to_str().expect("UTF-8 project path"),
            "--base",
            &base,
            "--scene",
            "a",
            "--take",
            "t1",
            "--field",
            "voice",
            "--value",
            "written",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = child.spawn().expect("spawn storyboard with closed stdout");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait for storyboard");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut frame = command();
    frame.args([
        "describe-frame",
        temp.path().to_str().expect("UTF-8 project path"),
        "a",
        "t1",
        "k1",
    ]);
    assert_eq!(json_stdout(frame)["take"]["text"]["voice"], "written");
}
