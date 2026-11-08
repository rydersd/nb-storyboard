use std::process::Command;

use assert_cmd::prelude::*;
use serde_json::Value;
use tempfile::TempDir;

fn storyboard() -> Command {
    Command::cargo_bin("storyboard").expect("storyboard binary")
}

fn json(command: &mut Command) -> Value {
    let output = command.output().expect("run storyboard");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

fn new_project() -> (TempDir, std::path::PathBuf, String) {
    let workspace = TempDir::new().expect("temporary workspace");
    let dir = workspace.path().join("story");
    let created = json(storyboard().args([
        "new",
        dir.to_str().expect("UTF-8 path"),
        "--title",
        "Four shots",
    ]));
    let version = created["version"].as_str().expect("version").to_owned();
    (workspace, dir, version)
}

fn write(dir: &std::path::Path, version: &str, args: &[&str]) -> String {
    let mut command = storyboard();
    command
        .args(args)
        .arg(dir)
        .args(["--base-version", version, "--author", "human"]);
    json(&mut command)["version"]
        .as_str()
        .expect("updated version")
        .to_owned()
}

#[test]
fn cli_walkthrough_builds_four_shots_without_json() {
    let (_workspace, dir, mut version) = new_project();
    version = write(&dir, &version, &["add-scene", "--title", "Opening"]);
    for title in ["Arrival", "Question", "Decision", "Exit"] {
        version = write(
            &dir,
            &version,
            &["add-shot", "--scene", "scene-1", "--title", title],
        );
    }

    let shown = json(storyboard().args(["show", dir.to_str().expect("UTF-8 path")]));
    assert_eq!(shown["shots"].as_array().expect("shots").len(), 4);
    assert_eq!(shown["shots"][0]["title"], "Arrival");
}

#[test]
fn cli_write_requires_author_or_nb_author() {
    let (_workspace, dir, version) = new_project();
    storyboard()
        .args([
            "add-scene",
            dir.to_str().expect("UTF-8 path"),
            "--base-version",
            &version,
            "--title",
            "Opening",
        ])
        .assert()
        .failure()
        .stderr(predicates::str::contains("\"hint\""));

    let mut command = storyboard();
    command.env("NB_AUTHOR", "human").args([
        "add-scene",
        dir.to_str().expect("UTF-8 path"),
        "--base-version",
        &version,
        "--title",
        "Opening",
    ]);
    assert!(json(&mut command)["version"].is_string());
}

#[test]
fn cli_undo_reverts_a_write() {
    let (_workspace, dir, version) = new_project();
    let version = write(&dir, &version, &["add-scene", "--title", "Opening"]);
    let undone = json(storyboard().args([
        "undo",
        dir.to_str().expect("UTF-8 path"),
        "--base-version",
        &version,
        "--author",
        "human",
    ]));
    assert!(undone["version"].is_string());
    assert!(
        json(storyboard().args(["show", dir.to_str().expect("UTF-8 path")]))["shots"]
            .as_array()
            .expect("shots")
            .is_empty()
    );
}

#[test]
fn cli_schema_and_errors_are_actionable() {
    let schema = json(storyboard().args(["schema"]));
    assert!(
        schema["ops"]
            .as_array()
            .expect("ops")
            .iter()
            .any(|op| op == "add_scene")
    );
    assert!(schema["layers"].get("text").is_some());

    let (_workspace, dir, version) = new_project();
    storyboard()
        .args([
            "select-take",
            dir.to_str().expect("UTF-8 path"),
            "--base-version",
            &version,
            "--author",
            "human",
            "--shot",
            "missing",
            "--take",
            "missing",
        ])
        .assert()
        .failure()
        .stderr(predicates::str::contains("\"hint\""));
}
