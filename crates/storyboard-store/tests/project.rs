use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use storyboard_core::{Author, Format, Op, Project, TextField};
use storyboard_store::{
    CommitError, StoreError, commit, create, history, open, records_since, version_of,
};
use tempfile::TempDir;

fn seed() -> TempDir {
    let temp = tempfile::tempdir().expect("temp project");
    fs::write(
        temp.path().join("project.json"),
        include_bytes!("../../storyboard-core/tests/fixtures/small.json"),
    )
    .expect("write fixture");
    temp
}

fn text(field: TextField, value: &str) -> Op {
    Op::SetTakeText {
        scene_id: "a".into(),
        take_id: "t1".into(),
        field,
        value: value.into(),
    }
}

fn reorder() -> Op {
    Op::ReorderCut {
        cut_id: "final".into(),
        order: vec!["occ-2".into(), "occ-1".into(), "occ-3".into()],
    }
}

fn commit_one(dir: &Path, base: &str, op: Op) -> storyboard_store::CommitRecord {
    commit(dir, base, vec![op], Author::Human).expect("commit succeeds")
}

fn project(dir: &Path) -> Project {
    open(dir).expect("open project").project
}

#[test]
fn open_reads_version_as_sha256_of_bytes() {
    let temp = seed();
    let bytes = fs::read(temp.path().join("project.json")).expect("read project");
    let loaded = open(temp.path()).expect("open project");
    assert_eq!(loaded.version, version_of(&bytes));
    assert_eq!(loaded.dir, temp.path());
}

#[test]
fn open_invalid_json_is_typed_error() {
    let temp = seed();
    let path = temp.path().join("project.json");
    fs::write(&path, "{").expect("corrupt project");
    match open(temp.path()) {
        Err(StoreError::InvalidJson { path: actual, .. }) => assert_eq!(actual, path),
        result => panic!("expected InvalidJson, got {result:?}"),
    }
}

#[test]
fn open_missing_is_not_a_project() {
    let temp = tempfile::tempdir().expect("temp directory");
    match open(temp.path()) {
        Err(StoreError::NotAProject(path)) => assert_eq!(path, temp.path().join("project.json")),
        result => panic!("expected NotAProject, got {result:?}"),
    }
}

#[cfg(unix)]
#[test]
fn open_refuses_symlinked_project_json() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().expect("temp directory");
    let outside = tempfile::NamedTempFile::new().expect("outside project");
    fs::write(
        outside.path(),
        include_bytes!("../../storyboard-core/tests/fixtures/small.json"),
    )
    .expect("write outside project");
    symlink(outside.path(), temp.path().join("project.json")).expect("symlink project");
    assert!(matches!(
        open(temp.path()),
        Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::InvalidInput
    ));
}

#[test]
fn create_refuses_existing() {
    let temp = seed();
    assert!(matches!(
        create(
            temp.path(),
            "Other",
            24,
            Format {
                width: 1440,
                height: 900,
            },
        ),
        Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists
    ));
}

#[test]
fn commit_writes_history_and_log() {
    let temp = seed();
    let old = fs::read(temp.path().join("project.json")).expect("old bytes");
    let base = version_of(&old);
    let record = commit_one(temp.path(), &base, text(TextField::Voice, "Voice"));

    let archives: Vec<PathBuf> = fs::read_dir(temp.path().join("history"))
        .expect("history directory")
        .map(|entry| entry.expect("history entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    assert_eq!(archives.len(), 1);
    assert_eq!(fs::read(&archives[0]).expect("archive bytes"), old);
    assert!(!record.rebased);
    assert_eq!(history(temp.path(), 10).expect("history").len(), 1);
    assert_eq!(
        project(temp.path()).scenes[0].takes[0].body.text.voice,
        "Voice"
    );
}

#[test]
fn commit_stale_non_overlapping_rebases() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    commit_one(temp.path(), &base, text(TextField::Voice, "Voice"));
    let record = commit_one(temp.path(), &base, reorder());
    assert!(record.rebased);
    let loaded = project(temp.path());
    assert_eq!(loaded.scenes[0].takes[0].body.text.voice, "Voice");
    assert_eq!(loaded.cuts[0].items[0].id, "occ-2");
}

#[test]
fn commit_stale_overlapping_conflicts() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let before = fs::read(temp.path().join("project.json")).expect("disk state");
    match commit(
        temp.path(),
        &base,
        vec![text(TextField::Voice, "B")],
        Author::Human,
    ) {
        Err(CommitError::Conflict {
            intervening,
            overlapping,
            ..
        }) => {
            assert_eq!(intervening, vec![first]);
            assert_eq!(overlapping.len(), 1);
            assert_eq!(overlapping[0].0, "take/a/t1/text/voice");
        }
        result => panic!("expected conflict, got {result:?}"),
    }
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("disk state"),
        before
    );
}

#[test]
fn commit_unknown_base_conflicts() {
    let temp = seed();
    match commit(
        temp.path(),
        "deadbeef",
        vec![text(TextField::Voice, "A")],
        Author::Human,
    ) {
        Err(CommitError::Conflict { intervening, .. }) => assert!(intervening.is_empty()),
        result => panic!("expected conflict, got {result:?}"),
    }
}

#[test]
fn commit_op_error_leaves_disk_unchanged() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let before = fs::read(temp.path().join("project.json")).expect("disk state");
    let result = commit(
        temp.path(),
        &base,
        vec![Op::RemoveScene {
            scene_id: "a".into(),
        }],
        Author::Human,
    );
    assert!(matches!(result, Err(CommitError::Op(_))));
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("disk state"),
        before
    );
    assert!(!temp.path().join("project.json.tmp").exists());
    assert!(!temp.path().join("history").exists());
}

#[test]
fn commit_is_serialized_across_processes() {
    let temp = seed();
    let original = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &original, text(TextField::Action, "First"));
    let lock_path = temp.path().join(".lock");
    let held = Arc::new(Barrier::new(2));
    let release = Arc::clone(&held);
    let lock = thread::spawn(move || {
        let file = File::create(lock_path).expect("create lock");
        file.lock().expect("hold lock");
        release.wait();
        thread::sleep(Duration::from_millis(200));
        file.unlock().expect("release lock");
    });
    held.wait();
    let base = first.version;
    let started = Instant::now();
    commit_one(temp.path(), &base, text(TextField::Voice, "Voice"));
    assert!(started.elapsed() >= Duration::from_millis(150));
    lock.join().expect("lock thread");
    let records = history(temp.path(), 10).expect("history");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].parent, records[1].version);
    assert_eq!(records[1].parent, original);
}

#[test]
fn crash_before_log_append_is_external_edit() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let stale = first.version.clone();
    let mut edited = project(temp.path());
    edited.title = "External edit".into();
    let external = serde_json::to_vec_pretty(&edited).expect("serialize external edit");
    fs::write(temp.path().join("project.json"), &external).expect("write external edit");
    let external_version = version_of(&external);
    let exact = commit_one(temp.path(), &external_version, text(TextField::Action, "B"));
    assert!(!exact.rebased);
    match commit(
        temp.path(),
        &stale,
        vec![text(TextField::Production, "C")],
        Author::Human,
    ) {
        Err(CommitError::Conflict { intervening, .. }) => assert!(intervening.is_empty()),
        result => panic!("expected external-edit conflict, got {result:?}"),
    }
}

#[test]
fn unlogged_edit_is_not_overwritten_after_exact_commit() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let mut edited = project(temp.path());
    edited.scenes[0].takes[0].body.text.voice = "External".into();
    let external = serde_json::to_vec_pretty(&edited).expect("serialize external edit");
    fs::write(temp.path().join("project.json"), &external).expect("write external edit");
    let external_version = version_of(&external);
    commit_one(
        temp.path(),
        &external_version,
        text(TextField::Action, "Exact"),
    );

    match commit(
        temp.path(),
        &first.version,
        vec![text(TextField::Voice, "Stale")],
        Author::Human,
    ) {
        Err(CommitError::Conflict { intervening, .. }) => assert!(intervening.is_empty()),
        result => panic!("expected external-edit conflict, got {result:?}"),
    }
    assert_eq!(
        project(temp.path()).scenes[0].takes[0].body.text.voice,
        "External"
    );
}

#[test]
fn commit_stale_after_external_edit_conflicts() {
    let temp = seed();
    let stale = open(temp.path()).expect("open").version;
    let mut edited = project(temp.path());
    edited.title = "External edit".into();
    fs::write(
        temp.path().join("project.json"),
        serde_json::to_vec_pretty(&edited).expect("serialize external edit"),
    )
    .expect("write external edit");
    match commit(
        temp.path(),
        &stale,
        vec![text(TextField::Voice, "A")],
        Author::Human,
    ) {
        Err(CommitError::Conflict { intervening, .. }) => assert!(intervening.is_empty()),
        result => panic!("expected conflict, got {result:?}"),
    }
}

#[test]
fn torn_log_tail_is_tolerated() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let log = temp.path().join("history/log.jsonl");
    fs::OpenOptions::new()
        .append(true)
        .open(&log)
        .expect("open log")
        .write_all(b"{\"version\":")
        .expect("write torn tail");
    let first = history(temp.path(), 10).expect("tolerated tail").remove(0);
    let second = commit_one(temp.path(), &first.version, text(TextField::Action, "B"));
    let third = commit_one(
        temp.path(),
        &second.version,
        text(TextField::Production, "C"),
    );
    let stale = commit_one(temp.path(), &first.version, text(TextField::Target, "D"));
    assert!(stale.rebased);
    assert_eq!(
        history(temp.path(), 10).expect("every landed commit"),
        vec![stale, third, second, first]
    );
}

#[test]
fn complete_record_missing_newline_is_kept() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let log = temp.path().join("history/log.jsonl");
    let mut bytes = fs::read(&log).expect("read log");
    assert_eq!(bytes.pop(), Some(b'\n'));
    fs::write(&log, bytes).expect("strip final newline");
    let second = commit_one(temp.path(), &first.version, text(TextField::Action, "B"));
    let third = commit_one(
        temp.path(),
        &second.version,
        text(TextField::Production, "C"),
    );
    assert_eq!(
        history(temp.path(), 10).expect("history"),
        vec![third, second, first]
    );
}

#[test]
fn torn_tail_inside_multibyte_char_is_tolerated() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &v0, text(TextField::Voice, "A"));
    let second = commit_one(temp.path(), &first.version, text(TextField::Action, "日"));
    let log = temp.path().join("history/log.jsonl");
    let bytes = fs::read(&log).expect("read log");
    let character = bytes
        .windows("日".len())
        .position(|slice| slice == "日".as_bytes())
        .expect("character");
    fs::write(&log, &bytes[..character + 1]).expect("tear character");
    assert_eq!(
        history(temp.path(), 10).expect("tolerated tail"),
        vec![first.clone()]
    );
    assert!(matches!(
        commit(
            temp.path(),
            &first.version,
            vec![text(TextField::Production, "stale")],
            Author::Human,
        ),
        Err(CommitError::Conflict { .. })
    ));
    assert_eq!(open(temp.path()).expect("open").version, second.version);
}

#[test]
fn stale_tmp_does_not_fail_commit() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    fs::write(temp.path().join("project.json.tmp"), b"stale").expect("write stale tmp");
    commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    let archives = fs::read_dir(temp.path().join("history"))
        .expect("history")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    assert_eq!(archives, 1);
}

#[cfg(unix)]
#[test]
fn failed_commit_leaves_no_history_file() {
    use std::os::unix::fs::symlink;

    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let before = fs::read(temp.path().join("project.json")).expect("project bytes");
    let outside = tempfile::NamedTempFile::new().expect("outside tmp");
    let tmp = temp.path().join("project.json.tmp");
    symlink(outside.path(), &tmp).expect("symlink tmp");
    assert!(
        commit(
            temp.path(),
            &base,
            vec![text(TextField::Voice, "A")],
            Author::Human
        )
        .is_err()
    );
    assert!(
        tmp.symlink_metadata()
            .expect("tmp metadata")
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_dir(temp.path().join("history"))
            .expect("history")
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .count(),
        0
    );
    assert!(
        temp.path()
            .join("history/log.jsonl")
            .symlink_metadata()
            .is_err()
    );
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("project bytes"),
        before
    );
}

#[cfg(unix)]
#[test]
fn dangling_log_symlink_fails_before_landing() {
    use std::os::unix::fs::symlink;

    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let history_dir = temp.path().join("history");
    fs::create_dir(&history_dir).expect("history dir");
    symlink(
        temp.path().join("missing-log"),
        history_dir.join("log.jsonl"),
    )
    .expect("log symlink");
    let before = fs::read(temp.path().join("project.json")).expect("project bytes");
    assert!(
        commit(
            temp.path(),
            &base,
            vec![text(TextField::Voice, "A")],
            Author::Human
        )
        .is_err()
    );
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("project bytes"),
        before
    );
}

#[test]
fn records_since_handles_first_parent_and_unknown_version() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &base, text(TextField::Voice, "A"));
    assert_eq!(
        records_since(temp.path(), &base).expect("records"),
        Some(vec![first])
    );
    assert_eq!(
        records_since(temp.path(), "unknown").expect("records"),
        None
    );
}

#[test]
fn create_makes_openable_project() {
    let temp = tempfile::tempdir().expect("temp project");
    let loaded = create(
        temp.path(),
        "New project",
        24,
        Format {
            width: 1440,
            height: 900,
        },
    )
    .expect("create project");
    for directory in ["assets", "history", ".cache"] {
        assert!(temp.path().join(directory).is_dir(), "missing {directory}");
    }
    assert_eq!(
        open(temp.path()).expect("open project").version,
        loaded.version
    );
    commit_one(
        temp.path(),
        &loaded.version,
        Op::SetProjectTitle {
            title: "Changed".into(),
        },
    );
}

#[test]
fn create_survives_leftover_tmp() {
    let temp = tempfile::tempdir().expect("temp project");
    let tmp = temp.path().join("project.json.tmp");
    fs::write(&tmp, b"interrupted create").expect("write leftover tmp");

    create(
        temp.path(),
        "Recovered",
        24,
        Format {
            width: 1440,
            height: 900,
        },
    )
    .expect("create after interrupted tmp");

    assert!(!tmp.exists());
    assert_eq!(open(temp.path()).expect("open").project.title, "Recovered");
}

#[test]
fn concurrent_create_has_one_winner() {
    let temp = tempfile::tempdir().expect("temp project");
    let dir = temp.path().to_path_buf();
    let barrier = Arc::new(Barrier::new(2));
    let titles = ["First", "Second"];
    let handles: Vec<_> = titles
        .into_iter()
        .map(|title| {
            let dir = dir.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                (
                    title,
                    create(
                        &dir,
                        title,
                        24,
                        Format {
                            width: 1440,
                            height: 900,
                        },
                    ),
                )
            })
        })
        .collect();
    let outcomes: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().expect("create thread"))
        .collect();

    let winners: Vec<_> = outcomes
        .iter()
        .filter_map(|(title, result)| result.as_ref().ok().map(|_| *title))
        .collect();
    assert_eq!(winners.len(), 1);
    assert!(outcomes.iter().any(|(_, result)| matches!(
        result,
        Err(StoreError::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists
    )));
    assert_eq!(open(temp.path()).expect("open").project.title, winners[0]);
    assert!(temp.path().join(".lock").is_file());
}

#[test]
fn create_with_invalid_fps_leaves_nothing() {
    let temp = tempfile::tempdir().expect("temp project");
    assert!(matches!(
        create(
            temp.path(),
            "Invalid",
            7,
            Format {
                width: 1440,
                height: 900
            }
        ),
        Err(StoreError::Invalid(_))
    ));
    for directory in ["assets", "history", ".cache"] {
        assert!(
            !temp.path().join(directory).exists(),
            "unexpected {directory}"
        );
    }
}

#[test]
fn empty_commit_writes_nothing() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    assert!(matches!(
        commit(temp.path(), &base, Vec::new(), Author::Human),
        Err(CommitError::EmptyCommit)
    ));
    assert!(!temp.path().join(".lock").exists());
    assert!(!temp.path().join("history").exists());
}

#[test]
fn commit_on_non_project_leaves_no_lock() {
    let temp = tempfile::tempdir().expect("temp directory");
    assert!(matches!(
        commit(
            temp.path(),
            "base",
            vec![text(TextField::Voice, "A")],
            Author::Human
        ),
        Err(CommitError::Store(StoreError::NotAProject(_)))
    ));
    assert!(!temp.path().join(".lock").exists());
}

#[test]
fn multi_op_inverses_apply_in_reverse() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let record = commit(
        temp.path(),
        &base,
        vec![text(TextField::Voice, "A"), text(TextField::Voice, "B")],
        Author::Human,
    )
    .expect("commit");
    assert_eq!(
        record.inverses,
        vec![text(TextField::Voice, "A"), text(TextField::Voice, "")]
    );
    let undo = commit(temp.path(), &record.version, record.inverses, Author::Human).expect("undo");
    assert!(!undo.rebased);
    let loaded = open(temp.path()).expect("open");
    assert!(loaded.project.scenes[0].takes[0].body.text.voice.is_empty());
    assert!(
        loaded.project.scenes[0].takes[0]
            .body
            .text
            .action
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn partial_archive_is_removed_on_write_failure() {
    let temp = seed();
    let before = fs::read(temp.path().join("project.json")).expect("project bytes");
    let binary = std::env::current_exe().expect("test binary");
    let status = Command::new("sh")
        .arg("-c")
        .arg("trap '' XFSZ; ulimit -f 8; exec \"$0\" --exact partial_archive_is_removed_on_write_failure_child --ignored --nocapture")
        .arg(binary)
        .env("STORYBOARD_STORE_PARTIAL_ARCHIVE_DIR", temp.path())
        .status()
        .expect("launch constrained child");
    assert!(status.success(), "constrained child failed: {status}");
    assert_eq!(
        fs::read(temp.path().join("project.json")).expect("project bytes"),
        before
    );
}

#[cfg(unix)]
#[test]
#[ignore]
fn partial_archive_is_removed_on_write_failure_child() {
    let dir = PathBuf::from(
        std::env::var_os("STORYBOARD_STORE_PARTIAL_ARCHIVE_DIR").expect("child project directory"),
    );
    let before = fs::read(dir.join("project.json")).expect("project bytes");
    let base = version_of(&before);
    let result = commit(
        &dir,
        &base,
        vec![text(TextField::Voice, &"x".repeat(8 * 1024))],
        Author::Human,
    );
    assert!(result.is_err(), "commit unexpectedly succeeded: {result:?}");
    let archives = fs::read_dir(dir.join("history"))
        .expect("history directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    assert_eq!(archives, 0, "partial archive was not removed");
    assert_eq!(
        fs::read(dir.join("project.json")).expect("project bytes"),
        before
    );
}
#[test]
fn concurrent_commits_all_land() {
    let temp = seed();
    let dir = temp.path().to_path_buf();
    let base = open(&dir).expect("open").version;
    let barrier = Arc::new(Barrier::new(8));
    let fields = [
        TextField::Voice,
        TextField::Action,
        TextField::Production,
        TextField::Target,
        TextField::Continuity,
        TextField::Speaker,
        TextField::Persona,
        TextField::Status,
    ];
    let handles: Vec<_> = fields
        .into_iter()
        .enumerate()
        .map(|(index, field)| {
            let dir = dir.clone();
            let base = base.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                commit(
                    &dir,
                    &base,
                    vec![text(field, &format!("value-{index}"))],
                    Author::Human,
                )
                .is_ok()
            })
        })
        .collect();
    for handle in handles {
        assert!(handle.join().expect("commit thread"));
    }
    let text = project(temp.path()).scenes[0].takes[0].body.text.clone();
    assert_eq!(text.voice, "value-0");
    assert_eq!(text.action, "value-1");
    assert_eq!(text.production, "value-2");
    assert_eq!(text.target, "value-3");
    assert_eq!(text.continuity, "value-4");
    assert_eq!(text.speaker, "value-5");
    assert_eq!(text.persona, "value-6");
    assert_eq!(text.status, "value-7");
    assert_eq!(history(temp.path(), 20).expect("history").len(), 8);
}
