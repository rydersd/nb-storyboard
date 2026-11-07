use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, SystemTime};

use storyboard_core::{Author, Op};
use storyboard_store::{commit, index, open, open_workspace, version_of, watch};
use tempfile::TempDir;

const FIXTURE: &[u8] = include_bytes!("../../storyboard-core/tests/fixtures/small.json");

#[cfg(feature = "render")]
fn render_asset(dir: &Path) {
    fn crc32(bytes: &[u8]) -> u32 {
        bytes.iter().fold(0xffff_ffff, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                if crc & 1 == 0 {
                    crc >> 1
                } else {
                    (crc >> 1) ^ 0xedb8_8320
                }
            })
        }) ^ 0xffff_ffff
    }

    fn chunk(png: &mut Vec<u8>, name: [u8; 4], data: &[u8]) {
        png.extend(
            u32::try_from(data.len())
                .expect("PNG chunk length")
                .to_be_bytes(),
        );
        png.extend(name);
        png.extend(data);
        let start = png.len() - data.len() - name.len();
        png.extend(crc32(&png[start..]).to_be_bytes());
    }

    let raw = [0, 255, 0, 0, 255];
    let checksum = raw.iter().fold((1_u32, 0_u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65_521;
        (a, (b + a) % 65_521)
    });
    let mut compressed = vec![0x78, 0x01, 0x01, 5, 0, 250, 255];
    compressed.extend(raw);
    compressed.extend(((checksum.1 << 16) | checksum.0).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, *b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
    chunk(&mut png, *b"IDAT", &compressed);
    chunk(&mut png, *b"IEND", &[]);
    let assets = dir.join("assets");
    fs::create_dir(&assets).expect("assets");
    fs::write(assets.join("a.png"), png).expect("image");
}

fn project(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).expect("create project directory");
    fs::write(dir.join("project.json"), FIXTURE).expect("write project fixture");
    dir
}

fn seeded_workspace() -> (TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().expect("create workspace");
    let first = project(root.path(), "first");
    let second = project(root.path(), "second");
    fs::create_dir(root.path().join("not-a-project")).expect("create plain directory");
    (root, first, second)
}

fn workspace_with_one_project() -> (TempDir, PathBuf) {
    let root = tempfile::tempdir().expect("create workspace");
    let dir = project(root.path(), "project");
    (root, dir)
}

#[cfg(feature = "render")]
fn png_idat(path: &Path) -> Vec<u8> {
    let png = fs::read(path).expect("read PNG");
    let mut offset = 8;
    while offset < png.len() {
        let length = u32::from_be_bytes(
            png[offset..offset + 4]
                .try_into()
                .expect("PNG chunk length"),
        ) as usize;
        let kind = &png[offset + 4..offset + 8];
        let data = &png[offset + 8..offset + 8 + length];
        if kind == b"IDAT" {
            return data.to_vec();
        }
        offset += 12 + length;
    }
    panic!("PNG has no IDAT chunk")
}

#[cfg(feature = "render")]
#[test]
fn render_asset_has_valid_adler_checksum() {
    let root = tempfile::tempdir().expect("create project root");
    render_asset(root.path());
    let idat = png_idat(&root.path().join("assets/a.png"));
    let checksum = u32::from_be_bytes(
        idat[idat.len() - 4..]
            .try_into()
            .expect("zlib Adler checksum"),
    );

    assert_eq!(checksum, 0x0500_01ff);
}

#[cfg(feature = "render")]
#[test]
fn index_cache_joins_thumbnail_to_relative_then_absolute_project_path() {
    let root = tempfile::tempdir_in(".").expect("create relative workspace");
    let current = std::env::current_dir().expect("current directory");
    let relative_root = root
        .path()
        .strip_prefix(&current)
        .expect("workspace is beneath current directory");
    let relative_dir = project(relative_root, "project");
    render_asset(&relative_dir);
    assert!(!relative_dir.is_absolute(), "fixture must start relative");
    let relative_workspace = storyboard_store::Workspace {
        root: relative_root.to_path_buf(),
        projects: vec![relative_dir.clone()],
    };
    let relative_thumbnail = index(&relative_workspace)[0]
        .thumbnail
        .clone()
        .expect("relative thumbnail");
    assert!(relative_thumbnail.starts_with(&relative_dir));
    let cache: serde_json::Value = serde_json::from_slice(
        &fs::read(relative_dir.join(".cache/index.json")).expect("read index cache"),
    )
    .expect("parse index cache");
    assert_eq!(
        cache["entry"]["thumbnail"],
        relative_thumbnail
            .file_name()
            .expect("thumbnail file name")
            .to_string_lossy()
            .as_ref()
    );

    let absolute_dir = relative_dir.canonicalize().expect("absolute project path");
    let absolute_workspace = storyboard_store::Workspace {
        root: root.path().canonicalize().expect("absolute workspace path"),
        projects: vec![absolute_dir.clone()],
    };
    let absolute_thumbnail = index(&absolute_workspace)[0]
        .thumbnail
        .clone()
        .expect("absolute thumbnail from cache");

    assert!(absolute_thumbnail.starts_with(&absolute_dir));
    assert!(absolute_thumbnail.is_file());
}

#[cfg(feature = "render")]
#[test]
fn index_cache_keeps_thumbnail_after_folder_rename() {
    let (root, old_dir) = workspace_with_one_project();
    render_asset(&old_dir);
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert!(index(&workspace)[0].thumbnail.is_some());

    let live_dir = root.path().join("renamed-project");
    fs::rename(&old_dir, &live_dir).expect("rename project folder");
    let renamed_workspace = open_workspace(root.path()).expect("open renamed workspace");
    let thumbnail = index(&renamed_workspace)[0]
        .thumbnail
        .clone()
        .expect("thumbnail after folder rename");

    assert!(thumbnail.starts_with(&live_dir));
    assert!(thumbnail.is_file());
}

#[cfg(feature = "render")]
#[test]
fn index_survives_unrenderable_project() {
    let root = tempfile::tempdir().expect("create workspace");
    let invalid_color = project(root.path(), "invalid-color");
    let huge_geometry = project(root.path(), "huge-geometry");
    let off_canvas = project(root.path(), "off-canvas");
    let good = project(root.path(), "good");
    for dir in [&invalid_color, &huge_geometry, &off_canvas, &good] {
        render_asset(dir);
    }
    let mut invalid: serde_json::Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    invalid["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][0]["fill"] =
        serde_json::Value::String("#aébbb".into());
    fs::write(
        invalid_color.join("project.json"),
        serde_json::to_vec(&invalid).expect("JSON"),
    )
    .expect("invalid-color project");
    let mut huge: serde_json::Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    huge["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][0]["width"] =
        serde_json::json!(1e7);
    fs::write(
        huge_geometry.join("project.json"),
        serde_json::to_vec(&huge).expect("JSON"),
    )
    .expect("huge project");
    let mut outside: serde_json::Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    outside["scenes"][0]["takes"][0]["body"]["keyframes"][0]["layers"][2]["x"] =
        serde_json::json!(2000.0);
    fs::write(
        off_canvas.join("project.json"),
        serde_json::to_vec(&outside).expect("JSON"),
    )
    .expect("off-canvas project");
    let valid: serde_json::Value = serde_json::from_slice(FIXTURE).expect("fixture JSON");
    fs::write(
        good.join("project.json"),
        serde_json::to_vec(&valid).expect("JSON"),
    )
    .expect("good project");
    let workspace = open_workspace(root.path()).expect("workspace");
    let entries = index(&workspace);
    assert_eq!(entries.len(), 4);
    assert!(
        entries
            .iter()
            .any(|entry| entry.dir == invalid_color && entry.thumbnail.is_none())
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.dir == huge_geometry && entry.thumbnail.is_none())
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.dir == off_canvas && entry.thumbnail.is_some()),
        "{entries:#?}"
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.dir == good && entry.thumbnail.is_some())
    );
}

fn receive_change(
    receiver: &std::sync::mpsc::Receiver<storyboard_store::Change>,
) -> storyboard_store::Change {
    receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("receive project.json change")
}

#[test]
fn index_lists_projects_in_dir() {
    let (root, first, second) = seeded_workspace();
    let workspace = open_workspace(root.path()).expect("open directory workspace");

    assert_eq!(workspace.projects, vec![first.clone(), second.clone()]);
    let entries = index(&workspace);
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| entry.title == "Small"));
    assert!(entries.iter().all(|entry| entry.scenes == 3));
    assert!(entries.iter().all(|entry| entry.root_cut_frames == 192));
    assert!(
        entries
            .iter()
            .all(|entry| entry.dir == first || entry.dir == second)
    );
}

#[test]
fn index_from_workspace_json() {
    let root = tempfile::tempdir().expect("create workspace");
    let relative = project(root.path(), "relative");
    let absolute_root = tempfile::tempdir().expect("create external project root");
    let absolute = project(absolute_root.path(), "absolute");
    fs::write(
        root.path().join("workspace.json"),
        serde_json::json!({ "projects": ["relative", absolute] }).to_string(),
    )
    .expect("write workspace manifest");

    let workspace = open_workspace(&root.path().join("workspace.json")).expect("open manifest");
    assert_eq!(workspace.root, root.path());
    assert_eq!(workspace.projects, vec![relative, absolute]);
    assert_eq!(index(&workspace).len(), 2);
}

#[test]
fn index_uses_cache_when_version_unchanged() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");

    let cache_path = dir.join(".cache/index.json");
    let mut cache: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache_path).expect("read cache")).expect("parse cache");
    cache["entry"]["title"] = serde_json::Value::String("Cached".into());
    fs::write(
        &cache_path,
        serde_json::to_vec(&cache).expect("serialize cache"),
    )
    .expect("write cache");

    assert_eq!(index(&workspace)[0].title, "Cached");
    let mut changed = FIXTURE.to_vec();
    changed.push(b'\n');
    fs::write(dir.join("project.json"), changed).expect("change project bytes");
    assert_eq!(index(&workspace)[0].title, "Small");
}

#[test]
fn index_skips_document_when_stat_matches() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let mut entries = index(&workspace);
    let expected = entries.remove(0);
    let project_path = dir.join("project.json");
    let modified = fs::metadata(&project_path)
        .expect("project metadata")
        .modified()
        .expect("project modification time");
    let replacement = String::from_utf8(fs::read(&project_path).expect("read project"))
        .expect("fixture is UTF-8")
        .replacen("Small", "Other", 1);
    assert_eq!(replacement.len(), FIXTURE.len());
    fs::write(&project_path, replacement).expect("replace project bytes");
    fs::File::open(&project_path)
        .expect("open project")
        .set_times(std::fs::FileTimes::new().set_modified(modified))
        .expect("restore modification time");

    assert_eq!(index(&workspace)[0].title, expected.title);
    assert_eq!(index(&workspace)[0].version, expected.version);
}

#[test]
fn index_treats_corrupt_cache_as_miss() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");
    fs::write(dir.join(".cache/index.json"), "not JSON").expect("corrupt cache");

    assert_eq!(index(&workspace)[0].title, "Small");
}

#[test]
fn index_treats_schema_mismatch_as_miss() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");

    let cache_path = dir.join(".cache/index.json");
    let mut cache: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache_path).expect("read cache")).expect("parse cache");
    cache["schema"] = serde_json::Value::from(999);
    cache["entry"]["title"] = serde_json::Value::String("Stale".into());
    fs::write(
        &cache_path,
        serde_json::to_vec(&cache).expect("serialize cache"),
    )
    .expect("write cache");

    assert_eq!(index(&workspace)[0].title, "Small");
}

#[test]
fn index_after_folder_rename_returns_live_path() {
    let (root, old_dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].dir, old_dir);

    let live_dir = root.path().join("renamed-project");
    fs::rename(&old_dir, &live_dir).expect("rename project folder");
    let renamed_workspace = open_workspace(root.path()).expect("open renamed workspace");
    let entry = index(&renamed_workspace).remove(0);

    assert_eq!(entry.dir, live_dir);
    assert_eq!(entry.title, "Small");
}

#[test]
fn index_after_rename_of_broken_project_has_no_stale_path() {
    let root = tempfile::tempdir().expect("create workspace");
    let old_dir = project(root.path(), "old-name");
    fs::write(old_dir.join("project.json"), "{").expect("write invalid JSON");
    let workspace = open_workspace(root.path()).expect("open workspace");
    let cold = index(&workspace).remove(0);
    let cold_broken = cold.broken.expect("cold broken reason");

    let new_dir = root.path().join("new-name");
    fs::rename(&old_dir, &new_dir).expect("rename broken project folder");
    let renamed_workspace = open_workspace(root.path()).expect("open renamed workspace");
    let warm = index(&renamed_workspace).remove(0);
    let warm_broken = warm.broken.expect("warm broken reason");

    assert_eq!(warm_broken, cold_broken);
    assert!(!warm_broken.contains("old-name"));
    assert!(!warm_broken.contains("new-name"));
}

#[test]
fn index_cache_hit_keeps_parsed_title_for_compile_failure() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");

    let cache_path = dir.join(".cache/index.json");
    let mut cache: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache_path).expect("read cache")).expect("parse cache");
    cache["entry"]["broken"] = serde_json::Value::String("missing cut: final".into());
    fs::write(
        &cache_path,
        serde_json::to_vec(&cache).expect("serialize cache"),
    )
    .expect("write cache");

    let entry = index(&workspace).remove(0);
    assert_eq!(entry.title, "Small");
    assert_eq!(entry.broken.as_deref(), Some("missing cut: final"));
}

#[cfg(unix)]
#[test]
fn index_does_not_cache_transient_failure() {
    use std::os::unix::fs::PermissionsExt;

    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let project_path = dir.join("project.json");
    fs::set_permissions(&project_path, fs::Permissions::from_mode(0o000))
        .expect("make project unreadable");
    let broken = index(&workspace).remove(0);
    assert!(broken.broken.is_some(), "unreadable project is broken");

    fs::set_permissions(&project_path, fs::Permissions::from_mode(0o644))
        .expect("restore project readability");
    let healthy = index(&workspace).remove(0);
    assert_eq!(healthy.title, "Small");
    assert_eq!(healthy.broken, None);
}

#[cfg(unix)]
#[test]
fn index_refuses_symlinked_project_json() {
    use std::os::unix::fs::symlink;

    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");
    let project_path = dir.join("project.json");
    let modified = fs::metadata(&project_path)
        .expect("project metadata")
        .modified()
        .expect("project modification time");
    let outside = tempfile::NamedTempFile::new().expect("create outside project");
    fs::write(outside.path(), FIXTURE).expect("write outside project");
    fs::File::open(outside.path())
        .expect("open outside project")
        .set_times(std::fs::FileTimes::new().set_modified(modified))
        .expect("match cached modification time");
    fs::remove_file(&project_path).expect("remove project");
    symlink(outside.path(), &project_path).expect("symlink project");

    let entry = index(&workspace).remove(0);
    assert!(entry.broken.is_some(), "symlinked project is broken");
    assert_eq!(entry.title, "project");
}

#[cfg(unix)]
#[test]
fn index_refuses_symlinked_cache_file() {
    use std::os::unix::fs::symlink;

    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    assert_eq!(index(&workspace)[0].title, "Small");
    let cache_path = dir.join(".cache/index.json");
    let outside = tempfile::NamedTempFile::new().expect("create outside cache");
    let mut cache: serde_json::Value =
        serde_json::from_slice(&fs::read(&cache_path).expect("read cache")).expect("parse cache");
    cache["entry"]["title"] = serde_json::Value::String("Outside".into());
    fs::write(
        outside.path(),
        serde_json::to_vec(&cache).expect("serialize outside cache"),
    )
    .expect("write outside cache");
    fs::remove_file(&cache_path).expect("remove cache");
    symlink(outside.path(), &cache_path).expect("symlink cache");

    assert_eq!(index(&workspace)[0].title, "Small");
    let outside_cache: serde_json::Value =
        serde_json::from_slice(&fs::read(outside.path()).expect("read outside cache"))
            .expect("parse outside cache");
    assert_eq!(outside_cache["entry"]["title"], "Outside");
}

#[cfg(unix)]
#[test]
fn index_refuses_symlinked_cache_dir() {
    use std::os::unix::fs::symlink;

    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let outside = tempfile::tempdir().expect("create outside cache directory");
    symlink(outside.path(), dir.join(".cache")).expect("symlink cache directory");

    assert_eq!(index(&workspace)[0].title, "Small");
    assert!(
        !outside.path().join("index.json").exists(),
        "cache write must not follow a symlinked directory"
    );
}

#[test]
fn index_lists_broken_project() {
    let root = tempfile::tempdir().expect("create workspace");
    let invalid_json = project(root.path(), "invalid-json");
    fs::write(invalid_json.join("project.json"), "{").expect("write invalid JSON");
    let invalid_document = project(root.path(), "invalid-document");
    let invalid = String::from_utf8(FIXTURE.to_vec())
        .expect("fixture is UTF-8")
        .replacen("\"fps\": 24", "\"fps\": 23", 1);
    fs::write(invalid_document.join("project.json"), invalid).expect("write invalid project");

    let workspace = open_workspace(root.path()).expect("open workspace");
    let entries = index(&workspace);
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(
            entry.title,
            entry.dir.file_name().unwrap().to_string_lossy()
        );
        assert!(
            entry.broken.is_some(),
            "{} should be broken",
            entry.dir.display()
        );
    }
}

#[test]
fn index_entry_is_small() {
    let root = tempfile::tempdir().expect("create workspace");
    let title_dir = project(root.path(), "title");
    let huge_title = "🦀".repeat(20_000);
    let document =
        String::from_utf8(fs::read(title_dir.join("project.json")).expect("read project"))
            .expect("fixture is UTF-8")
            .replacen("Small", &huge_title, 1);
    fs::write(title_dir.join("project.json"), document).expect("write huge title");

    let broken_dir = project(root.path(), "broken");
    let huge_status = "🦀".repeat(20_000);
    let broken_document =
        String::from_utf8(fs::read(broken_dir.join("project.json")).expect("read project"))
            .expect("fixture is UTF-8")
            .replacen("\"unreviewed\"", &format!("\"{huge_status}\""), 1);
    fs::write(broken_dir.join("project.json"), broken_document).expect("write invalid status");

    let workspace = open_workspace(root.path()).expect("open workspace");
    let entries = index(&workspace);
    let title_entry = entries
        .iter()
        .find(|entry| entry.dir == title_dir)
        .expect("find title entry");
    let broken_entry = entries
        .iter()
        .find(|entry| entry.dir == broken_dir)
        .expect("find broken entry");
    let broken = broken_entry
        .broken
        .as_deref()
        .expect("broken status reason");

    assert_eq!(title_entry.title.len(), 200);
    assert_eq!(title_entry.title.chars().count(), 50);
    assert!(broken.len() <= 200);
    assert!(broken.ends_with('🦀'));
    assert!(
        serde_json::to_vec(title_entry)
            .expect("serialize title entry")
            .len()
            < 1024
    );
    assert!(
        serde_json::to_vec(broken_entry)
            .expect("serialize broken entry")
            .len()
            < 1024
    );
}

#[test]
fn watch_emits_on_commit() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let (_watcher, receiver) = watch(&workspace).expect("watch workspace");
    let base = open(&dir).expect("open project").version;
    let record = commit(
        &dir,
        &base,
        vec![Op::SetProjectTitle {
            title: "Changed".into(),
        }],
        Author::Human,
    )
    .expect("commit project");

    let change = receive_change(&receiver);
    assert_eq!(change.dir, dir);
    assert_eq!(change.version, record.version);
    fs::write(dir.join("history/ignored.json"), "{}").expect("write history entry");
    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(250)),
        Err(RecvTimeoutError::Timeout)
    );
}

#[test]
fn watch_emits_nothing_for_failed_commit() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let before_commit = version_of(&fs::read(dir.join("project.json")).expect("read project"));
    let (_watcher, receiver) = watch(&workspace).expect("watch workspace");

    assert!(
        commit(
            &dir,
            "not-a-version",
            vec![Op::SetProjectTitle {
                title: "Uncommitted".into(),
            }],
            Author::Human,
        )
        .is_err()
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(250)),
        Err(RecvTimeoutError::Timeout)
    );
    assert_eq!(
        version_of(&fs::read(dir.join("project.json")).expect("read project")),
        before_commit
    );
}

#[test]
fn watch_ignores_metadata_only_change() {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let (_watcher, receiver) = watch(&workspace).expect("watch workspace");
    let project_path = dir.join("project.json");
    fs::File::open(&project_path)
        .expect("open project")
        .set_times(std::fs::FileTimes::new().set_modified(SystemTime::now()))
        .expect("touch project");
    #[cfg(unix)]
    {
        fs::set_permissions(&project_path, fs::Permissions::from_mode(0o600))
            .expect("tighten project permissions");
        fs::set_permissions(&project_path, fs::Permissions::from_mode(0o644))
            .expect("restore project permissions");
    }

    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(500)),
        Err(RecvTimeoutError::Timeout)
    );
}

#[test]
fn watch_survives_missing_manifest_entry() {
    let root = tempfile::tempdir().expect("create workspace");
    let good = project(root.path(), "good");
    let manifest = root.path().join("workspace.json");
    fs::write(
        &manifest,
        serde_json::json!({ "projects": ["good", "gone"] }).to_string(),
    )
    .expect("write workspace manifest");
    let workspace = open_workspace(&manifest).expect("open workspace manifest");
    let base = open(&good).expect("open good project").version;
    let (_watcher, receiver) = watch(&workspace).expect("watch remaining project");
    let record = commit(
        &good,
        &base,
        vec![Op::SetProjectTitle {
            title: "Changed".into(),
        }],
        Author::Human,
    )
    .expect("commit good project");

    assert_eq!(receive_change(&receiver).version, record.version);
}

#[test]
fn watch_emits_during_long_burst() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let before_burst = version_of(&fs::read(dir.join("project.json")).expect("read project"));
    let (_watcher, receiver) = watch(&workspace).expect("watch workspace");
    let project_path = dir.join("project.json");
    let writer = thread::spawn(move || {
        for count in 1..=12 {
            let mut bytes = FIXTURE.to_vec();
            bytes.extend(std::iter::repeat_n(b' ', count));
            fs::write(&project_path, bytes).expect("write burst event");
            thread::sleep(Duration::from_millis(75));
        }
    });

    let change = receiver
        .recv_timeout(Duration::from_millis(800))
        .expect("emit before burst ends");
    assert_eq!(change.dir, dir);
    assert_ne!(change.version, before_burst);
    writer.join().expect("join burst writer");
}

#[test]
fn watch_ignores_lock_cache_and_tmp_writes() {
    let (root, dir) = workspace_with_one_project();
    let workspace = open_workspace(root.path()).expect("open workspace");
    let (_watcher, receiver) = watch(&workspace).expect("watch workspace");
    fs::write(dir.join(".lock"), "lock").expect("write lock");
    fs::create_dir_all(dir.join(".cache")).expect("create cache directory");
    fs::write(dir.join(".cache/x"), "cache").expect("write cache entry");
    fs::write(dir.join("project.json.tmp"), FIXTURE).expect("write project temp");

    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(500)),
        Err(RecvTimeoutError::Timeout)
    );
}
