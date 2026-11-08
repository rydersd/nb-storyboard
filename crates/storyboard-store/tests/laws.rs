use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use proptest::prelude::*;
use serde_json::{Map, Value, json};
use storyboard_core::ops::{RestoreAction, RestoreTarget};
use storyboard_core::{AgentAuthor, Author, Format, Op, Pin};
use storyboard_store::{
    CommitError, cache_put, commit, create, history, import_source, open, prune_cache, version_of,
};

fn format() -> Format {
    Format {
        width: 1920,
        height: 1080,
        extra: Map::new(),
    }
}

fn agent(name: &str) -> Author {
    Author::Agent {
        agent: AgentAuthor {
            name: name.into(),
            extra: Map::new(),
        },
        extra: Map::new(),
    }
}

fn project() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary project");
    create(directory.path(), "Law project", 24, format()).expect("create project");
    directory
}

fn add_scene(id: &str, title: &str) -> Op {
    Op::AddScene {
        id: Some(id.into()),
        title: title.into(),
        index: None,
    }
}

fn update_scene(id: &str, title: &str) -> Op {
    Op::UpdateScene {
        scene: id.into(),
        patch: Map::from_iter([("title".into(), json!(title))]),
    }
}

fn sticky(id: &str, author: Author) -> Op {
    Op::AddSticky {
        id: Some(id.into()),
        text: "Generated note".into(),
        kind: "note".into(),
        author,
        pin: Pin::None,
        created: "2026-11-07T00:00:00Z".into(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn law_no_lost_work(first in "[A-Za-z0-9]{1,12}", second in "[A-Za-z0-9]{1,12}", overlaps in any::<bool>()) {
        let directory = project();
        let initial = open(directory.path()).expect("initial open").version;
        let a = commit(directory.path(), &initial, vec![add_scene("scene-a", "A")], Author::Human, None).expect("scene a");
        let b = commit(directory.path(), &a.version, vec![add_scene("scene-b", "B")], Author::Human, None).expect("scene b");
        let first_title = format!("first-{first}");
        let second_title = format!("second-{second}");
        let landed = commit(directory.path(), &b.version, vec![update_scene("scene-a", &first_title)], Author::Human, None).expect("first edit");
        let target = if overlaps { "scene-a" } else { "scene-b" };
        let stale = commit(directory.path(), &b.version, vec![update_scene(target, &second_title)], Author::Human, None);
        let loaded = open(directory.path()).expect("open after stale write");
        let scene_a = loaded.project.scenes.iter().find(|scene| scene.id == "scene-a").expect("scene a");
        let scene_b = loaded.project.scenes.iter().find(|scene| scene.id == "scene-b").expect("scene b");
        prop_assert_eq!(&scene_a.title, &first_title, "the first landed edit was overwritten");
        if overlaps {
            let conflicted = matches!(stale, Err(CommitError::Conflict { .. }));
            prop_assert!(conflicted);
            prop_assert_eq!(scene_b.title.as_str(), "B");
            prop_assert_eq!(loaded.version, landed.version);
        } else {
            let rebased = stale.expect("disjoint stale edit rebases");
            prop_assert!(rebased.rebased);
            prop_assert_eq!(&scene_b.title, &second_title);
        }
    }

    #[test]
    fn law_unbroken_history(titles in prop::collection::vec("[A-Za-z0-9]{1,10}", 1..8), torn in "[A-Za-z0-9{:]{1,12}") {
        let directory = project();
        let initial = open(directory.path()).expect("initial open").version;
        let mut current = initial.clone();
        for (index, title) in titles.iter().enumerate() {
            let record = commit(
                directory.path(),
                &current,
                vec![add_scene(&format!("scene-{index}"), title)],
                Author::Human,
                None,
            ).expect("generated commit");
            prop_assert_eq!(&record.parent, &current);
            current = record.version;
        }

        let log = directory.path().join("history/log.jsonl");
        OpenOptions::new().append(true).open(&log).expect("open log").write_all(torn.as_bytes()).expect("write torn tail");
        prop_assert!(open(directory.path()).is_ok(), "a torn log tail made the project unopenable");
        let final_record = commit(
            directory.path(),
            &current,
            vec![add_scene("scene-final", "Final")],
            Author::Human,
            None,
        ).expect("commit repairs torn tail");

        let mut records = history(directory.path(), usize::MAX).expect("history");
        records.reverse();
        let mut parent = initial;
        for record in &records {
            prop_assert_eq!(&record.parent, &parent);
            let archive = directory.path().join("history").join(format!("archive-{}.json", record.parent));
            let archived = fs::read(&archive).expect("parent archive");
            prop_assert_eq!(version_of(&archived), record.parent.clone());
            parent = record.version.clone();
        }
        let disk = fs::read(directory.path().join("project.json")).expect("project bytes");
        prop_assert_eq!(version_of(&disk), final_record.version);
        prop_assert_eq!(parent, version_of(&disk));
        prop_assert!(open(directory.path()).is_ok());
    }

    #[test]
    fn law_honest_authorship(other_agent in any::<bool>()) {
        let directory = project();
        let initial = open(directory.path()).expect("initial open").version;

        let human = commit(
            directory.path(),
            &initial,
            vec![sticky("sticky-human", Author::Human)],
            Author::Human,
            None,
        ).expect("human authors human sticky");

        let committer = agent("committer");
        let dishonest_author = if other_agent { agent("someone-else") } else { Author::Human };
        let dishonest = commit(
            directory.path(),
            &human.version,
            vec![sticky("sticky-dishonest", dishonest_author)],
            committer.clone(),
            None,
        );
        prop_assert!(dishonest.is_err(), "an agent landed a sticky under another author");
        prop_assert!(!open(directory.path()).expect("open").project.stickies.iter().any(|item| item.id == "sticky-dishonest"));

        let honest = commit(
            directory.path(),
            &human.version,
            vec![sticky("sticky-agent", committer.clone())],
            committer.clone(),
            None,
        ).expect("agent authors its own sticky");
        let internal_authorship_change = commit(
            directory.path(),
            &honest.version,
            vec![Op::RestoreChanges {
                changes: vec![storyboard_core::RestoreChange {
                    action: RestoreAction::SetField {
                        target: RestoreTarget::Sticky {
                            sticky: "sticky-agent".into(),
                        },
                        field: "author".into(),
                        value: Some(json!("human")),
                    },
                }],
            }],
            committer.clone(),
            None,
        );
        prop_assert!(internal_authorship_change.is_err(), "public commit accepted an internal author rewrite");
        let change_author = commit(
            directory.path(),
            &honest.version,
            vec![Op::UpdateSticky {
                sticky: "sticky-agent".into(),
                patch: Map::from_iter([("author".into(), json!("human"))]),
            }],
            committer.clone(),
            None,
        );
        prop_assert!(change_author.is_err(), "stored authorship was mutable");
        let stored = open(directory.path()).expect("open").project.stickies.into_iter().find(|item| item.id == "sticky-agent").expect("agent sticky");
        prop_assert_eq!(stored.author, committer);
    }

    #[test]
    #[cfg(unix)]
    fn law_containment(segment in "[A-Za-z0-9]{1,12}", payload in prop::collection::vec(any::<u8>(), 0..64)) {
        use std::os::unix::fs::symlink;

        let directory = project();
        let input = tempfile::NamedTempFile::new().expect("input");
        fs::write(input.path(), &payload).expect("input bytes");
        let traversal = Path::new("sources").join("..").join(format!("{segment}.bin"));
        prop_assert!(import_source(directory.path(), input.path(), &traversal).is_err());
        let escaped = directory.path().join(format!("{segment}.bin"));
        prop_assert!(!escaped.exists());

        let outside = tempfile::tempdir().expect("outside cache");
        fs::create_dir(outside.path().join("content")).expect("outside content");
        let marker = outside.path().join("content/keep");
        fs::write(&marker, b"keep").expect("marker");
        fs::rename(directory.path().join(".cache"), directory.path().join(".cache-real")).expect("move cache");
        symlink(outside.path(), directory.path().join(".cache")).expect("cache symlink");

        prop_assert!(cache_put(directory.path(), &payload).is_err(), "cache_put followed a symlink outside the project");
        prop_assert!(prune_cache(directory.path(), 0).is_err(), "prune_cache followed a symlink outside the project");
        prop_assert_eq!(fs::read(&marker).expect("outside marker survived"), b"keep");
        prop_assert_eq!(fs::read_dir(outside.path().join("content")).expect("outside content").count(), 1);
    }

    #[test]
    fn law_round_trip(key in "[a-z]{1,10}", value in "[A-Za-z0-9]{0,20}") {
        let directory = project();
        let initial = open(directory.path()).expect("initial open").version;
        let scene = commit(directory.path(), &initial, vec![add_scene("scene-1", "One")], Author::Human, None).expect("scene");
        let shot = commit(
            directory.path(),
            &scene.version,
            vec![Op::AddShot {
                scene: "scene-1".into(),
                id: Some("shot-1".into()),
                title: "Shot".into(),
                index: None,
            }],
            Author::Human,
            None,
        ).expect("shot");

        let path = directory.path().join("project.json");
        let mut document: Value = serde_json::from_slice(&fs::read(&path).expect("project bytes")).expect("project json");
        let name = format!("future_{key}");
        let future = json!({"value": value, "nested": [1, 2, 3]});
        document.as_object_mut().expect("project object").insert(name.clone(), future.clone());
        document["format"].as_object_mut().expect("format object").insert(name.clone(), future.clone());
        document["layout"].as_object_mut().expect("layout object").insert(name.clone(), future.clone());
        document["scenes"][0].as_object_mut().expect("scene object").insert(name.clone(), future.clone());
        document["scenes"][0]["shots"][0].as_object_mut().expect("shot object").insert(name.clone(), future.clone());
        document["scenes"][0]["shots"][0]["takes"][0].as_object_mut().expect("take object").insert(name.clone(), future.clone());
        document["scenes"][0]["shots"][0]["takes"][0]["panels"][0].as_object_mut().expect("panel object").insert(name.clone(), future.clone());
        let bytes = serde_json::to_vec_pretty(&document).expect("serialize unknown fields");
        fs::write(&path, &bytes).expect("write unknown fields");
        let hand_version = version_of(&bytes);
        let _ = shot;
        commit(
            directory.path(),
            &hand_version,
            vec![update_scene("scene-1", "Rewritten")],
            Author::Human,
            None,
        ).expect("rewrite through store");

        let rewritten: Value = serde_json::from_slice(&fs::read(&path).expect("rewritten bytes")).expect("rewritten json");
        prop_assert_eq!(&rewritten[&name], &future);
        prop_assert_eq!(&rewritten["format"][&name], &future);
        prop_assert_eq!(&rewritten["layout"][&name], &future);
        prop_assert_eq!(&rewritten["scenes"][0][&name], &future);
        prop_assert_eq!(&rewritten["scenes"][0]["shots"][0][&name], &future);
        prop_assert_eq!(&rewritten["scenes"][0]["shots"][0]["takes"][0][&name], &future);
        prop_assert_eq!(&rewritten["scenes"][0]["shots"][0]["takes"][0]["panels"][0][&name], &future);
    }
}
