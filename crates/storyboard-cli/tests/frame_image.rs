#![cfg(feature = "render")]

use std::fs;

use assert_cmd::Command;
use image::{GenericImageView, ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use storyboard_store::{Workspace, index};
use tempfile::TempDir;

const FIXTURE: &[u8] = include_bytes!("../../storyboard-core/tests/fixtures/small.json");

fn project(with_asset: bool) -> TempDir {
    let temp = tempfile::tempdir().expect("temporary project directory");
    fs::write(temp.path().join("project.json"), FIXTURE).expect("fixture project");
    if with_asset {
        let assets = temp.path().join("assets");
        fs::create_dir(&assets).expect("assets directory");
        RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]))
            .save_with_format(assets.join("a.png"), ImageFormat::Png)
            .expect("generated fixture PNG");
    }
    temp
}

fn workspace_project(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).expect("project directory");
    fs::write(dir.join("project.json"), FIXTURE).expect("fixture project");
    let assets = dir.join("assets");
    fs::create_dir(&assets).expect("assets directory");
    RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]))
        .save_with_format(assets.join("a.png"), ImageFormat::Png)
        .expect("generated fixture PNG");
    dir
}

#[test]
fn frame_image_writes_png() {
    let temp = project(true);
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "frame-image",
            temp.path().to_str().expect("UTF-8 path"),
            "a",
            "t1",
            "k1",
            "--width",
            "480",
        ])
        .output()
        .expect("run frame-image");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: Value = serde_json::from_slice(&output.stdout).expect("JSON stdout");
    let path = response["path"].as_str().expect("snapshot path");
    assert_eq!(response["width"], 480);
    assert_eq!(response["height"], 300);
    assert_eq!(
        image::load_from_memory(&fs::read(path).expect("snapshot PNG"))
            .expect("decode PNG")
            .dimensions(),
        (480, 300)
    );
}

#[test]
fn index_has_thumbnail_with_render() {
    let temp = project(true);
    let entries = index(&Workspace {
        root: temp.path().to_path_buf(),
        projects: vec![temp.path().to_path_buf()],
    });
    let thumbnail = entries[0].thumbnail.as_ref().expect("thumbnail path");
    assert_eq!(
        image::image_dimensions(thumbnail)
            .expect("thumbnail dimensions")
            .0,
        320
    );
}

#[test]
fn index_thumbnail_failure_is_none() {
    let temp = project(false);
    let entries = index(&Workspace {
        root: temp.path().to_path_buf(),
        projects: vec![temp.path().to_path_buf()],
    });
    assert_eq!(entries[0].thumbnail, None);
    assert_eq!(entries[0].broken, None);
}

#[test]
fn list_projects_survives_unrenderable_project() {
    let workspace = tempfile::tempdir().expect("workspace");
    let invalid_color = workspace_project(workspace.path(), "invalid-color");
    let huge_geometry = workspace_project(workspace.path(), "huge-geometry");
    let off_canvas = workspace_project(workspace.path(), "off-canvas");
    let good = workspace_project(workspace.path(), "good");
    let mut invalid: Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    invalid["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][0]["fill"] =
        Value::String("#aébbb".into());
    fs::write(
        invalid_color.join("project.json"),
        serde_json::to_vec(&invalid).expect("JSON"),
    )
    .expect("invalid-color project");
    let mut huge: Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    huge["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][0]["width"] =
        serde_json::json!(1e7);
    fs::write(
        huge_geometry.join("project.json"),
        serde_json::to_vec(&huge).expect("JSON"),
    )
    .expect("huge project");
    let mut outside: Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    outside["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][2]["x"] =
        serde_json::json!(2000.0);
    fs::write(
        off_canvas.join("project.json"),
        serde_json::to_vec(&outside).expect("JSON"),
    )
    .expect("off-canvas project");
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "list-projects",
            workspace.path().to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("run list-projects");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let entries = serde_json::from_slice::<Vec<Value>>(&output.stdout).expect("JSON stdout");
    assert_eq!(entries.len(), 4);
    for (dir, has_thumbnail) in [
        (&invalid_color, false),
        (&huge_geometry, false),
        (&off_canvas, true),
        (&good, true),
    ] {
        let entry = entries
            .iter()
            .find(|entry| entry["dir"] == Value::String(dir.to_string_lossy().into_owned()))
            .expect("workspace entry");
        assert_eq!(entry["thumbnail"].is_string(), has_thumbnail, "{entry}");
        assert!(entry["broken"].is_null(), "{entry}");
    }
}

#[test]
fn frame_image_refuses_symlinked_cache() {
    let temp = project(true);
    let outside = tempfile::tempdir().expect("outside cache");
    std::os::unix::fs::symlink(outside.path(), temp.path().join(".cache")).expect("cache symlink");
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "frame-image",
            temp.path().to_str().expect("UTF-8 path"),
            "a",
            "t1",
            "k1",
        ])
        .output()
        .expect("run frame-image");
    assert!(!output.status.success());
    assert!(
        fs::read_dir(outside.path())
            .expect("outside remains readable")
            .next()
            .is_none()
    );
}

fn render_named_frame(dir: &std::path::Path, scene: &str, take: &str, keyframe: &str) -> Value {
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "frame-image",
            dir.to_str().expect("UTF-8 project path"),
            scene,
            take,
            keyframe,
            "--width",
            "16",
        ])
        .output()
        .expect("render named frame");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("frame JSON")
}

#[test]
fn frame_image_snapshot_names_do_not_collide_or_exceed_component_limit() {
    let temp = project(true);
    let mut value: Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    let template = value["scenes"][0].clone();
    let long = "x".repeat(120);
    for (scene, take, keyframe) in [
        ("a-b".to_owned(), "c".to_owned(), "k".to_owned()),
        (long.clone(), long.clone(), long.clone()),
    ] {
        let mut added = template.clone();
        added["id"] = Value::String(scene);
        added["takes"][0]["id"] = Value::String(take);
        added["takes"][0]["body"]["keyframes"][0]["id"] = Value::String(keyframe);
        added["takes"][0]["body"]["keyframes"] =
            Value::Array(vec![added["takes"][0]["body"]["keyframes"][0].clone()]);
        added["takes"] = Value::Array(vec![added["takes"][0].clone()]);
        value["scenes"].as_array_mut().expect("scenes").push(added);
    }
    let mut collision_take = template["takes"][0].clone();
    collision_take["id"] = Value::String("b-c".into());
    collision_take["body"]["keyframes"][0]["id"] = Value::String("k".into());
    collision_take["body"]["keyframes"] =
        Value::Array(vec![collision_take["body"]["keyframes"][0].clone()]);
    value["scenes"][0]["takes"]
        .as_array_mut()
        .expect("scene a takes")
        .push(collision_take);
    fs::write(
        temp.path().join("project.json"),
        serde_json::to_vec(&value).expect("project JSON"),
    )
    .expect("expanded project");

    let first = render_named_frame(temp.path(), "a-b", "c", "k");
    let second = render_named_frame(temp.path(), "a", "b-c", "k");
    let long_result = render_named_frame(temp.path(), &long, &long, &long);
    assert_ne!(first["path"], second["path"]);
    for result in [first, second, long_result] {
        let name = std::path::Path::new(result["path"].as_str().expect("snapshot path"))
            .file_name()
            .expect("snapshot filename")
            .to_string_lossy();
        assert!(
            name.len() < 255,
            "snapshot component was {} bytes",
            name.len()
        );
    }
}

#[test]
fn frame_image_refuses_explicit_project_json_output() {
    let temp = project(true);
    let original = fs::read(temp.path().join("project.json")).expect("original project");
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "frame-image",
            temp.path().to_str().expect("UTF-8 path"),
            "a",
            "t1",
            "k1",
            "--out",
            temp.path()
                .join("project.json")
                .to_str()
                .expect("UTF-8 output path"),
        ])
        .output()
        .expect("run frame-image");
    assert!(
        !output.status.success(),
        "frame-image overwrote project.json"
    );
    let error: Value = serde_json::from_slice(&output.stderr).expect("CLI error JSON");
    assert_eq!(error["error"]["kind"], "validation");
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("preserved project"),
        original
    );
}

#[test]
fn frame_image_refuses_parent_segments_after_a_symlink() {
    let temp = project(true);
    let original = fs::read(temp.path().join("project.json")).expect("original project");
    let outside = tempfile::tempdir().expect("outside directory");
    let link = outside.path().join("lnk");
    std::os::unix::fs::symlink(temp.path().join("assets"), &link).expect("assets symlink");

    for output_path in [
        link.join("..").join("project.json"),
        temp.path().join(".cache").join("..").join("project.json"),
    ] {
        fs::create_dir_all(temp.path().join(".cache")).expect("cache directory");
        let output = Command::cargo_bin("storyboard")
            .expect("storyboard binary")
            .args([
                "frame-image",
                temp.path().to_str().expect("UTF-8 path"),
                "a",
                "t1",
                "k1",
                "--out",
                output_path.to_str().expect("UTF-8 output path"),
            ])
            .output()
            .expect("run frame-image");
        assert!(
            !output.status.success(),
            "frame-image accepted {output_path:?}"
        );
        let error: Value = serde_json::from_slice(&output.stderr).expect("CLI error JSON");
        assert_eq!(error["error"]["kind"], "validation");
        assert_eq!(
            fs::read(temp.path().join("project.json")).expect("preserved project"),
            original
        );
    }

    let allowed = temp.path().join(".cache").join("sub").join("frame.png");
    let output = Command::cargo_bin("storyboard")
        .expect("storyboard binary")
        .args([
            "frame-image",
            temp.path().to_str().expect("UTF-8 path"),
            "a",
            "t1",
            "k1",
            "--out",
            allowed.to_str().expect("UTF-8 output path"),
        ])
        .output()
        .expect("run frame-image");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(allowed.is_file(), "allowed cache output was not written");
}
