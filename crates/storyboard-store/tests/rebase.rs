use std::fs;
use std::path::Path;

use storyboard_core::{Author, Op, TextField};
use storyboard_store::{CommitError, commit, history, open};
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

fn commit_one(dir: &Path, base: &str, op: Op, author: Author) -> storyboard_store::CommitRecord {
    commit(dir, base, vec![op], author).expect("commit succeeds")
}

#[test]
fn rebase_two_hops_stale() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    let a = commit_one(temp.path(), &v0, text(TextField::Voice, "A"), Author::Human);
    let b = commit_one(temp.path(), &v0, reorder(), Author::Human);
    assert!(b.rebased);
    let c = commit_one(
        temp.path(),
        &v0,
        text(TextField::Action, "C"),
        Author::Human,
    );
    assert!(c.rebased);
    match commit(
        temp.path(),
        &v0,
        vec![text(TextField::Voice, "D")],
        Author::Human,
    ) {
        Err(CommitError::Conflict {
            intervening,
            overlapping,
            ..
        }) => {
            assert_eq!(intervening, vec![a.clone(), b.clone(), c]);
            assert_eq!(overlapping.len(), 1);
            assert_eq!(overlapping[0].0, "take/a/t1/text/voice");
        }
        result => panic!("expected conflict, got {result:?}"),
    }
}

#[test]
fn rebase_against_rebased_inverse() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    commit_one(temp.path(), &v0, text(TextField::Voice, "A"), Author::Human);
    let b = commit_one(temp.path(), &v0, reorder(), Author::Human);
    commit_one(
        temp.path(),
        &b.version,
        b.inverses[0].clone(),
        Author::Human,
    );
    let loaded = open(temp.path()).expect("open");
    assert_eq!(loaded.project.cuts[0].items[0].id, "occ-1");
}

#[test]
fn author_is_recorded() {
    let temp = seed();
    let base = open(temp.path()).expect("open").version;
    let author = Author::Agent {
        name: "claude".into(),
    };
    let record = commit_one(
        temp.path(),
        &base,
        text(TextField::Voice, "A"),
        author.clone(),
    );
    assert_eq!(record.author, author);
    assert_eq!(history(temp.path(), 1).expect("history")[0].author, author);
}

#[test]
fn history_limit_and_order() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    let first = commit_one(temp.path(), &v0, text(TextField::Voice, "A"), Author::Human);
    let second = commit_one(
        temp.path(),
        &first.version,
        text(TextField::Action, "B"),
        Author::Human,
    );
    let third = commit_one(
        temp.path(),
        &second.version,
        text(TextField::Production, "C"),
        Author::Human,
    );
    assert_eq!(
        history(temp.path(), 2).expect("history"),
        vec![third, second]
    );
}

#[test]
fn rebased_op_on_removed_target_is_conflict() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    let removed = commit_one(
        temp.path(),
        &v0,
        Op::RemoveOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
        },
        Author::Human,
    );
    let stale = Op::SetOccurrence {
        cut_id: "final".into(),
        occurrence_id: "occ-1".into(),
        patch: storyboard_core::OccurrencePatch {
            in_frame: Some(1),
            ..Default::default()
        },
    };
    match commit(temp.path(), &v0, vec![stale], Author::Human) {
        Err(CommitError::Conflict { intervening, .. }) => assert_eq!(intervening, vec![removed]),
        result => panic!("expected conflict, got {result:?}"),
    }
}

#[test]
fn rebased_validation_failure_is_conflict() {
    let temp = seed();
    let v0 = open(temp.path()).expect("open").version;
    let prior = commit_one(temp.path(), &v0, text(TextField::Voice, "A"), Author::Human);
    let invalid = Op::SetTakeDuration {
        scene_id: "a".into(),
        take_id: "t1".into(),
        duration: -1.0,
    };
    match commit(temp.path(), &v0, vec![invalid], Author::Human) {
        Err(CommitError::Conflict { intervening, .. }) => assert_eq!(intervening, vec![prior]),
        result => panic!("expected conflict, got {result:?}"),
    }
}
