use std::collections::BTreeSet;

use serde_json::{Map, Value, json};
use storyboard_core::{
    Author, ClipSource, Op, Pin, Position, Project, RefTarget, Scene, ShotSource, apply,
    footprint::{disjoint, overlaps},
    validate,
};

const SMALL: &str = include_str!("fixtures/small.json");

fn fixture() -> Project {
    serde_json::from_str(SMALL).expect("the small fixture is a project")
}

fn patch(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn shot_source(shot: &str, take: Option<&str>) -> ClipSource {
    ClipSource::Shot(ShotSource {
        shot: shot.into(),
        take: take.map(str::to_owned),
        extra: Map::new(),
        source_extra: Map::new(),
    })
}

fn seed_unknown_fields(project: &mut Project) {
    project.extra.insert("project_future".into(), json!(true));
    project.scenes[0]
        .extra
        .insert("scene_future".into(), json!({"kept": true}));
    project.scenes[0].shots[0]
        .extra
        .insert("shot_future".into(), json!([1, 2, 3]));
    project.scenes[0].shots[0].takes[0]
        .extra
        .insert("take_future".into(), json!("yes"));
    project.scenes[0].shots[0].takes[0].panels[0]
        .extra
        .insert("panel_future".into(), json!(7));
    project.scenes[0].shots[0].takes[0].panels[0].layers[0]
        .extra
        .insert("layer_future".into(), json!(false));
    project
        .layout
        .positions
        .get_mut("shot:shot-1")
        .unwrap()
        .extra
        .insert("position_future".into(), json!("preserved"));
}

fn run_setup(project: &mut Project, op: Op) {
    apply(project, &op).unwrap_or_else(|error| panic!("setup {op:?} failed: {error:?}"));
}

fn no_setup(_: &mut Project) {}

fn setup_empty_scene(project: &mut Project) {
    project.scenes.insert(
        1,
        Scene {
            id: "scene-empty".into(),
            title: "Empty".into(),
            shots: Vec::new(),
            extra: Map::new(),
        },
    );
}

fn setup_extra_shot(project: &mut Project) {
    run_setup(
        project,
        Op::AddShot {
            scene: "scene-1".into(),
            id: Some("shot-extra".into()),
            title: "Extra".into(),
            index: Some(0),
        },
    );
}

fn setup_extra_panel(project: &mut Project) {
    run_setup(
        project,
        Op::AddPanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            id: Some("panel-extra".into()),
            time: Some(1.0),
            index: Some(1),
        },
    );
}

fn setup_extra_layer(project: &mut Project) {
    run_setup(
        project,
        Op::AddLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            id: Some("layer-extra".into()),
            layer_type: "box".into(),
            fields: Map::new(),
            index: Some(1),
        },
    );
}

fn setup_extra_sticky(project: &mut Project) {
    run_setup(
        project,
        Op::AddSticky {
            id: Some("sticky-extra".into()),
            text: "Extra".into(),
            kind: "note".into(),
            author: Author::Human,
            pin: Pin::None,
            created: "2026-11-07T00:00:01Z".into(),
        },
    );
}

fn setup_refs(project: &mut Project) {
    project
        .scenes
        .iter_mut()
        .flat_map(|scene| &mut scene.shots)
        .find(|shot| shot.id == "shot-1")
        .unwrap()
        .refs = vec!["refs/first.png".into(), "refs/second.png".into()];
}

#[derive(Clone)]
struct Case {
    name: &'static str,
    setup: fn(&mut Project),
    op: Op,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "batch",
            setup: no_setup,
            op: Op::Batch {
                ops: vec![
                    Op::UpdateShot {
                        shot: "shot-1".into(),
                        patch: patch([("title", json!("Nested"))]),
                    },
                    Op::Batch {
                        ops: vec![Op::SetActiveCut { cut: None }],
                    },
                ],
            },
        },
        Case {
            name: "add_scene",
            setup: no_setup,
            op: Op::AddScene {
                id: Some("scene-new".into()),
                title: "New".into(),
                index: Some(1),
            },
        },
        Case {
            name: "remove_scene",
            setup: setup_empty_scene,
            op: Op::RemoveScene {
                scene: "scene-empty".into(),
            },
        },
        Case {
            name: "move_scene",
            setup: no_setup,
            op: Op::MoveScene {
                scene: "scene-2".into(),
                index: 0,
            },
        },
        Case {
            name: "update_scene",
            setup: no_setup,
            op: Op::UpdateScene {
                scene: "scene-1".into(),
                patch: patch([("title", json!("Changed"))]),
            },
        },
        Case {
            name: "add_shot",
            setup: no_setup,
            op: Op::AddShot {
                scene: "scene-1".into(),
                id: Some("shot-new".into()),
                title: "New".into(),
                index: Some(1),
            },
        },
        Case {
            name: "remove_shot",
            setup: setup_extra_shot,
            op: Op::RemoveShot {
                shot: "shot-extra".into(),
            },
        },
        Case {
            name: "move_shot",
            setup: no_setup,
            op: Op::MoveShot {
                shot: "shot-2".into(),
                index: 0,
            },
        },
        Case {
            name: "update_shot",
            setup: no_setup,
            op: Op::UpdateShot {
                shot: "shot-2".into(),
                patch: patch([("action", json!("Changed"))]),
            },
        },
        Case {
            name: "add_take",
            setup: no_setup,
            op: Op::AddTake {
                shot: "shot-2".into(),
                id: Some("take-new".into()),
                name: "Alternate".into(),
                index: Some(0),
            },
        },
        Case {
            name: "remove_take",
            setup: no_setup,
            op: Op::RemoveTake {
                shot: "shot-1".into(),
                take: "take-1".into(),
            },
        },
        Case {
            name: "move_take",
            setup: no_setup,
            op: Op::MoveTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
                index: 0,
            },
        },
        Case {
            name: "update_take",
            setup: no_setup,
            op: Op::UpdateTake {
                shot: "shot-1".into(),
                take: "take-1".into(),
                patch: patch([("name", json!("Changed"))]),
            },
        },
        Case {
            name: "select_take",
            setup: no_setup,
            op: Op::SelectTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
            },
        },
        Case {
            name: "duplicate_take",
            setup: no_setup,
            op: Op::DuplicateTake {
                shot: "shot-1".into(),
                take: "take-1".into(),
                id: Some("take-copy".into()),
                index: Some(1),
            },
        },
        Case {
            name: "add_panel",
            setup: no_setup,
            op: Op::AddPanel {
                shot: "shot-2".into(),
                take: "take-3".into(),
                id: Some("panel-new".into()),
                time: None,
                index: Some(0),
            },
        },
        Case {
            name: "remove_panel",
            setup: setup_extra_panel,
            op: Op::RemovePanel {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
            },
        },
        Case {
            name: "move_panel",
            setup: setup_extra_panel,
            op: Op::MovePanel {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-extra".into(),
                index: 0,
            },
        },
        Case {
            name: "update_panel",
            setup: no_setup,
            op: Op::UpdatePanel {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                patch: patch([("title", json!("Changed"))]),
            },
        },
        Case {
            name: "add_layer",
            setup: no_setup,
            op: Op::AddLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                id: Some("layer-new".into()),
                layer_type: "box".into(),
                fields: Map::new(),
                index: Some(0),
            },
        },
        Case {
            name: "remove_layer",
            setup: setup_extra_layer,
            op: Op::RemoveLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                layer: "layer-1".into(),
            },
        },
        Case {
            name: "move_layer",
            setup: setup_extra_layer,
            op: Op::MoveLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                layer: "layer-extra".into(),
                index: 0,
            },
        },
        Case {
            name: "update_layer",
            setup: no_setup,
            op: Op::UpdateLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                layer: "layer-1".into(),
                patch: patch([("label", json!("Changed"))]),
            },
        },
        Case {
            name: "add_sticky",
            setup: no_setup,
            op: Op::AddSticky {
                id: Some("sticky-new".into()),
                text: "Note".into(),
                kind: "note".into(),
                author: Author::Human,
                pin: Pin::None,
                created: "2026-11-07T00:00:01Z".into(),
            },
        },
        Case {
            name: "remove_sticky",
            setup: setup_extra_sticky,
            op: Op::RemoveSticky {
                sticky: "sticky-1".into(),
            },
        },
        Case {
            name: "move_sticky",
            setup: setup_extra_sticky,
            op: Op::MoveSticky {
                sticky: "sticky-extra".into(),
                index: 0,
            },
        },
        Case {
            name: "update_sticky",
            setup: no_setup,
            op: Op::UpdateSticky {
                sticky: "sticky-1".into(),
                patch: patch([("pin", json!("shot:shot-2"))]),
            },
        },
        Case {
            name: "add_clip",
            setup: no_setup,
            op: Op::AddClip {
                cut: "cut-alt".into(),
                id: Some("clip-new".into()),
                source: shot_source("shot-2", None),
                index: Some(0),
            },
        },
        Case {
            name: "remove_clip",
            setup: no_setup,
            op: Op::RemoveClip {
                cut: "cut-main".into(),
                clip: "clip-1".into(),
            },
        },
        Case {
            name: "reorder_clip",
            setup: no_setup,
            op: Op::ReorderClip {
                cut: "cut-main".into(),
                clip: "clip-2".into(),
                index: 0,
            },
        },
        Case {
            name: "update_clip",
            setup: no_setup,
            op: Op::UpdateClip {
                cut: "cut-main".into(),
                clip: "clip-1".into(),
                patch: patch([("in", json!(1)), ("out", json!(12)), ("slot", json!(14))]),
            },
        },
        Case {
            name: "add_cut",
            setup: no_setup,
            op: Op::AddCut {
                id: Some("cut-new".into()),
                name: "New".into(),
                index: Some(1),
            },
        },
        Case {
            name: "remove_cut",
            setup: no_setup,
            op: Op::RemoveCut {
                cut: "cut-main".into(),
            },
        },
        Case {
            name: "set_active_cut",
            setup: no_setup,
            op: Op::SetActiveCut {
                cut: Some("cut-alt".into()),
            },
        },
        Case {
            name: "move_shot_between_scenes",
            setup: no_setup,
            op: Op::MoveShotBetweenScenes {
                shot: "shot-2".into(),
                scene: "scene-2".into(),
                index: 1,
            },
        },
        Case {
            name: "add_ref",
            setup: no_setup,
            op: Op::AddRef {
                target: RefTarget::Shot {
                    shot: "shot-1".into(),
                },
                reference: "refs/door.png".into(),
                index: Some(0),
            },
        },
        Case {
            name: "remove_ref",
            setup: setup_refs,
            op: Op::RemoveRef {
                target: RefTarget::Shot {
                    shot: "shot-1".into(),
                },
                reference: "refs/first.png".into(),
            },
        },
        Case {
            name: "resolve_sticky",
            setup: no_setup,
            op: Op::ResolveSticky {
                sticky: "sticky-1".into(),
            },
        },
        Case {
            name: "reply_sticky",
            setup: no_setup,
            op: Op::ReplySticky {
                sticky: "sticky-1".into(),
                id: Some("sticky-reply".into()),
                text: "Reply".into(),
                kind: "note".into(),
                author: Author::Human,
                created: "2026-11-07T00:00:02Z".into(),
            },
        },
        Case {
            name: "move_node",
            setup: no_setup,
            op: Op::MoveNode {
                node: "shot:shot-1".into(),
                position: Some(Position {
                    x: 50.0,
                    y: 60.0,
                    extra: Map::new(),
                }),
            },
        },
    ]
}

fn named_case(name: &str) -> Case {
    cases()
        .into_iter()
        .find(|case| case.name == name)
        .unwrap_or_else(|| panic!("missing case {name}"))
}

fn assert_case_inverts(name: &str) {
    let case = named_case(name);
    let mut project = fixture();
    seed_unknown_fields(&mut project);
    (case.setup)(&mut project);
    let original = project.clone();
    let applied = apply(&mut project, &case.op)
        .unwrap_or_else(|error| panic!("{} failed: {error:?}", case.name));
    assert_ne!(project, original, "{} body must not be a no-op", case.name);
    for inverse in &applied.inverse {
        assert!(
            inverse.is_internal(),
            "inverse must be internal: {inverse:?}"
        );
        inverse
            .check_public()
            .expect_err("an inverse must be refused by the public operation layer");
        apply(&mut project, inverse).expect("internal inverse applies inside the core");
    }
    assert_eq!(project, original, "{} must invert exactly", case.name);
}

macro_rules! inverse_tests {
    ($($test:ident => $name:literal;)+) => {$ (
        #[test]
        fn $test() { assert_case_inverts($name); }
    )+};
}

inverse_tests! {
    op_batch_inverts => "batch";
    op_add_scene_inverts => "add_scene";
    op_remove_scene_inverts => "remove_scene";
    op_move_scene_inverts => "move_scene";
    op_update_scene_inverts => "update_scene";
    op_add_shot_inverts => "add_shot";
    op_remove_shot_inverts => "remove_shot";
    op_move_shot_inverts => "move_shot";
    op_update_shot_inverts => "update_shot";
    op_add_take_inverts => "add_take";
    op_remove_take_inverts => "remove_take";
    op_move_take_inverts => "move_take";
    op_update_take_inverts => "update_take";
    op_select_take_inverts => "select_take";
    op_duplicate_take_inverts => "duplicate_take";
    op_add_panel_inverts => "add_panel";
    op_remove_panel_inverts => "remove_panel";
    op_move_panel_inverts => "move_panel";
    op_update_panel_inverts => "update_panel";
    op_add_layer_inverts => "add_layer";
    op_remove_layer_inverts => "remove_layer";
    op_move_layer_inverts => "move_layer";
    op_update_layer_inverts => "update_layer";
    op_add_sticky_inverts => "add_sticky";
    op_remove_sticky_inverts => "remove_sticky";
    op_move_sticky_inverts => "move_sticky";
    op_update_sticky_inverts => "update_sticky";
    op_add_clip_inverts => "add_clip";
    op_remove_clip_inverts => "remove_clip";
    op_reorder_clip_inverts => "reorder_clip";
    op_update_clip_inverts => "update_clip";
    op_add_cut_inverts => "add_cut";
    op_remove_cut_inverts => "remove_cut";
    op_set_active_cut_inverts => "set_active_cut";
    op_move_shot_between_scenes_inverts => "move_shot_between_scenes";
    op_add_ref_inverts => "add_ref";
    op_remove_ref_inverts => "remove_ref";
    op_resolve_sticky_inverts => "resolve_sticky";
    op_reply_sticky_inverts => "reply_sticky";
    op_move_node_inverts => "move_node";
}

#[test]
fn every_public_op_changes_the_project_and_has_no_noop_body() {
    for case in cases() {
        assert_case_inverts(case.name);
        println!("| {} | detected by exact-change/inverse test |", case.name);
    }
}

#[test]
fn op_json_round_trips_every_op_and_every_inverse() {
    for case in cases() {
        let wire = serde_json::to_string(&case.op).expect("public op serializes");
        let decoded: Op = serde_json::from_str(&wire).expect("public op deserializes");
        assert_eq!(decoded, case.op, "public op round trip: {}", case.name);

        let mut project = fixture();
        (case.setup)(&mut project);
        let applied = apply(&mut project, &case.op).expect("case applies");
        for inverse in applied.inverse {
            let wire = serde_json::to_string(&inverse).expect("inverse serializes");
            let decoded: Op = serde_json::from_str(&wire).unwrap_or_else(|error| {
                panic!("inverse deserializes for {}: {error}; {wire}", case.name)
            });
            assert_eq!(decoded, inverse, "inverse round trip: {}", case.name);
        }
    }
}

#[test]
fn check_public_recurses_through_batches_and_sticky_authors_recurse() {
    let public = Op::Batch {
        ops: vec![Op::Batch {
            ops: vec![Op::AddSticky {
                id: Some("nested".into()),
                text: "Nested".into(),
                kind: "note".into(),
                author: Author::Human,
                pin: Pin::None,
                created: "2026-11-07T00:00:01Z".into(),
            }],
        }],
    };
    public
        .check_public()
        .expect("public nested batch is accepted");
    assert_eq!(public.sticky_authors(), [&Author::Human]);

    let mut project = fixture();
    let inverse = apply(
        &mut project,
        &Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!("Changed"))]),
        },
    )
    .unwrap()
    .inverse
    .pop()
    .unwrap();
    let nested = Op::Batch {
        ops: vec![Op::Batch { ops: vec![inverse] }],
    };
    assert!(nested.is_internal());
    assert!(nested.check_public().is_err());
}

#[test]
fn op_patch_rejects_unknown_field_with_field_and_options() {
    let mut project = fixture();
    let error = apply(
        &mut project,
        &Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("future", json!(true))]),
        },
    )
    .expect_err("unknown patches must be rejected");
    assert_eq!(error.field, "patch.future");
    assert!(error.valid.contains(&"title".to_owned()));
    assert!(error.issues.iter().all(|issue| !issue.field.is_empty()));
}

#[test]
fn op_errors_always_name_fields_and_valid_options_when_choices_exist() {
    let mut project = fixture();
    let errors = [
        apply(
            &mut project,
            &Op::MoveScene {
                scene: "missing".into(),
                index: 0,
            },
        )
        .unwrap_err(),
        apply(
            &mut project,
            &Op::SetActiveCut {
                cut: Some("missing".into()),
            },
        )
        .unwrap_err(),
        apply(
            &mut project,
            &Op::AddLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                id: None,
                layer_type: "video".into(),
                fields: Map::new(),
                index: None,
            },
        )
        .unwrap_err(),
    ];
    for error in errors {
        assert!(!error.field.is_empty(), "{error:?}");
        assert!(!error.valid.is_empty(), "{error:?}");
        assert!(error.issues.iter().all(|issue| !issue.field.is_empty()));
    }
}

#[test]
fn op_new_shot_has_take_and_panel_and_reports_every_created_id() {
    let mut project = fixture();
    let applied = apply(
        &mut project,
        &Op::AddShot {
            scene: "scene-1".into(),
            id: Some("shot-new".into()),
            title: "New".into(),
            index: None,
        },
    )
    .unwrap();
    let shot = project.scenes[0].shots.last().unwrap();
    assert_eq!(shot.takes.len(), 1);
    assert_eq!(shot.takes[0].panels.len(), 1);
    assert_eq!(shot.selected_take, shot.takes[0].id);
    assert_eq!(
        applied.created_ids.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            shot.id.clone(),
            shot.takes[0].id.clone(),
            shot.takes[0].panels[0].id.clone(),
        ])
    );
}

#[test]
fn duplicate_take_reports_take_panel_and_layer_ids() {
    let mut project = fixture();
    let applied = apply(
        &mut project,
        &Op::DuplicateTake {
            shot: "shot-1".into(),
            take: "take-1".into(),
            id: Some("take-copy".into()),
            index: None,
        },
    )
    .unwrap();
    let copy = project.scenes[0].shots[0].takes.last().unwrap();
    let expected = BTreeSet::from([
        copy.id.clone(),
        copy.panels[0].id.clone(),
        copy.panels[0].layers[0].id.clone(),
    ]);
    assert_eq!(
        applied.created_ids.into_iter().collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn op_remove_shot_in_use_names_cuts() {
    let mut project = fixture();
    let error = apply(
        &mut project,
        &Op::RemoveShot {
            shot: "shot-1".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error.field, "shot.shot-1");
    assert!(error.message.contains("Main"));
    assert_eq!(error.valid, ["cut-main"]);
}

#[test]
fn op_remove_selected_take_reselects_and_inverse_restores_selection() {
    assert_eq!(fixture().scenes[0].shots[0].selected_take, "take-1");
    assert_case_inverts("remove_take");
}

#[test]
fn op_remove_unpins_and_reports() {
    let mut project = fixture();
    setup_extra_panel(&mut project);
    let applied = apply(
        &mut project,
        &Op::RemovePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
        },
    )
    .unwrap();
    assert_eq!(applied.unpinned_stickies, ["sticky-1"]);
    assert_eq!(project.stickies[0].pin, Pin::None);
}

#[test]
fn footprint_remove_claims_subtree_pins_layout_references_order_and_freed_ids() {
    let mut project = fixture();
    setup_extra_panel(&mut project);
    let applied = apply(
        &mut project,
        &Op::RemovePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
        },
    )
    .unwrap();
    for expected in [
        "shot/shot-1/take/take-1/panel/panel-1",
        "shot/shot-1/take/take-1/order",
        "shot/shot-1/timing",
        "sticky/sticky-1",
        "ids/panel",
        "ids/layer",
    ] {
        assert!(
            applied.footprints.iter().any(|path| path == expected),
            "{expected}"
        );
    }
}

#[test]
fn footprint_groups_timing_trim_and_required_reads() {
    let mut project = fixture();
    let duration = apply(
        &mut project,
        &Op::UpdateShot {
            shot: "shot-2".into(),
            patch: patch([("duration", json!(2.0))]),
        },
    )
    .unwrap();
    let mut project = fixture();
    let panel_time = apply(
        &mut project,
        &Op::UpdatePanel {
            shot: "shot-2".into(),
            take: "take-3".into(),
            panel: "panel-3".into(),
            patch: patch([("time", json!(0.5))]),
        },
    )
    .unwrap();
    assert!(!disjoint(&duration.footprints, &panel_time.footprints));
    assert!(duration.footprints.contains(&"shot/shot-2/timing".into()));
    assert!(panel_time.footprints.contains(&"shot/shot-2/timing".into()));

    let mut project = fixture();
    let trim = apply(
        &mut project,
        &Op::UpdateClip {
            cut: "cut-main".into(),
            clip: "clip-1".into(),
            patch: patch([("in", json!(1)), ("slot", json!(2))]),
        },
    )
    .unwrap();
    assert!(
        trim.footprints
            .contains(&"cut/cut-main/clip/clip-1/trim".into())
    );

    let mut project = fixture();
    let add_clip = apply(
        &mut project,
        &Op::AddClip {
            cut: "cut-alt".into(),
            id: Some("clip-read".into()),
            source: shot_source("shot-1", Some("take-1")),
            index: None,
        },
    )
    .unwrap();
    assert!(add_clip.footprints.contains(&"shot/shot-1".into()));
    assert!(
        add_clip
            .footprints
            .contains(&"shot/shot-1/take/take-1".into())
    );
}

#[test]
fn footprints_are_hierarchical_on_segment_boundaries() {
    assert!(overlaps(
        "shot/H/take/T",
        "shot/H/take/T/panel/P/field/title"
    ));
    assert!(!overlaps("shot/H", "shot/H2"));
    assert!(!overlaps("shot/H/take/T", "shot/H/take/T2"));
}

#[test]
fn add_panel_defaults_follow_the_last_panel_and_name_duration_when_full() {
    let mut project = fixture();
    let applied = apply(
        &mut project,
        &Op::AddPanel {
            shot: "shot-2".into(),
            take: "take-3".into(),
            id: Some("panel-default".into()),
            time: None,
            index: None,
        },
    )
    .unwrap();
    let panel = project.scenes[0].shots[1].takes[0].panels.last().unwrap();
    assert_eq!(panel.time, 1.0 / 24.0);
    assert_eq!(applied.created_ids, ["panel-default"]);

    let mut empty = fixture();
    empty.scenes[0].shots[1].takes[0].panels.clear();
    apply(
        &mut empty,
        &Op::AddPanel {
            shot: "shot-2".into(),
            take: "take-3".into(),
            id: Some("panel-zero".into()),
            time: None,
            index: None,
        },
    )
    .unwrap();
    assert_eq!(empty.scenes[0].shots[1].takes[0].panels[0].time, 0.0);

    let mut full = fixture();
    full.scenes[0].shots[1].takes[0].panels[0].time = 23.0 / 24.0;
    let error = apply(
        &mut full,
        &Op::AddPanel {
            shot: "shot-2".into(),
            take: "take-3".into(),
            id: None,
            time: None,
            index: None,
        },
    )
    .unwrap_err();
    assert_eq!(error.field, "shot.shot-2.duration");
    assert!(error.message.contains("duration"));
}

#[test]
fn add_layer_image_requires_src_and_text_requires_only_text() {
    let mut project = fixture();
    let missing = apply(
        &mut project,
        &Op::AddLayer {
            shot: "shot-2".into(),
            take: "take-3".into(),
            panel: "panel-3".into(),
            id: None,
            layer_type: "image".into(),
            fields: Map::new(),
            index: None,
        },
    )
    .unwrap_err();
    assert_eq!(missing.field, "fields.src");

    apply(
        &mut project,
        &Op::AddLayer {
            shot: "shot-2".into(),
            take: "take-3".into(),
            panel: "panel-3".into(),
            id: Some("image-layer".into()),
            layer_type: "image".into(),
            fields: patch([("src", json!("refs/image.png"))]),
            index: None,
        },
    )
    .unwrap();
    apply(
        &mut project,
        &Op::AddLayer {
            shot: "shot-2".into(),
            take: "take-3".into(),
            panel: "panel-3".into(),
            id: Some("text-layer".into()),
            layer_type: "text".into(),
            fields: patch([("text", json!("Hello"))]),
            index: None,
        },
    )
    .unwrap();
}

#[test]
fn op_move_shot_keeps_identity() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::MoveShotBetweenScenes {
            shot: "shot-2".into(),
            scene: "scene-2".into(),
            index: 1,
        },
    )
    .unwrap();
    let shot = project.scenes[1]
        .shots
        .iter()
        .find(|shot| shot.id == "shot-2")
        .unwrap();
    assert_eq!(shot.takes[0].id, "take-3");
}

#[test]
fn move_node_uses_typed_layout_keys_and_preserves_unknown_fields() {
    let mut project = fixture();
    project
        .layout
        .positions
        .get_mut("shot:shot-1")
        .unwrap()
        .extra
        .insert("future".into(), json!(true));
    apply(
        &mut project,
        &Op::MoveNode {
            node: "shot:shot-1".into(),
            position: Some(Position {
                x: 77.0,
                y: 88.0,
                extra: Map::new(),
            }),
        },
    )
    .unwrap();
    assert_eq!(
        project.layout.positions["shot:shot-1"].extra["future"],
        json!(true)
    );
    let error = apply(
        &mut project,
        &Op::MoveNode {
            node: "shot-1".into(),
            position: None,
        },
    )
    .unwrap_err();
    assert_eq!(error.field, "node");
    assert!(error.valid.contains(&"shot:shot-1".into()));
}

fn pair_fixture() -> Project {
    let mut project = fixture();
    seed_unknown_fields(&mut project);
    setup_empty_scene(&mut project);
    setup_extra_shot(&mut project);
    setup_extra_panel(&mut project);
    setup_extra_layer(&mut project);
    setup_extra_sticky(&mut project);
    setup_refs(&mut project);
    assert!(validate(&project).is_empty());
    project
}

fn pair_ops() -> Vec<(&'static str, Op)> {
    cases()
        .into_iter()
        .map(|case| (case.name, case.op))
        .collect()
}

#[test]
fn footprint_disjoint_pairs_commute_and_inverse_keeps_the_other_change() {
    let base = pair_fixture();
    let operations = pair_ops();
    let mut effects = Vec::new();
    for (name, op) in &operations {
        let mut project = base.clone();
        let effect = apply(&mut project, op)
            .unwrap_or_else(|error| panic!("pair operation {name} must apply: {error:?}"));
        assert_ne!(
            project, base,
            "pair operation {name} must change the fixture"
        );
        effects.push(effect);
    }

    let mut checked = 0usize;
    for left_index in 0..operations.len() {
        for right_index in (left_index + 1)..operations.len() {
            if !disjoint(
                &effects[left_index].footprints,
                &effects[right_index].footprints,
            ) {
                continue;
            }
            checked += 1;
            let (left_name, left) = &operations[left_index];
            let (right_name, right) = &operations[right_index];

            let mut left_then_right = base.clone();
            let left_applied = apply(&mut left_then_right, left).unwrap_or_else(|error| {
                panic!("{left_name} then {right_name}: left failed: {error:?}")
            });
            apply(&mut left_then_right, right).unwrap_or_else(|error| {
                panic!("{left_name} then {right_name}: right failed: {error:?}")
            });

            let mut right_then_left = base.clone();
            apply(&mut right_then_left, right).unwrap_or_else(|error| {
                panic!("{right_name} then {left_name}: right failed: {error:?}")
            });
            apply(&mut right_then_left, left).unwrap_or_else(|error| {
                panic!("{right_name} then {left_name}: left failed: {error:?}")
            });
            assert_eq!(
                left_then_right, right_then_left,
                "disjoint pair must commute: {left_name} / {right_name}"
            );

            for inverse in &left_applied.inverse {
                apply(&mut left_then_right, inverse).unwrap_or_else(|error| {
                    panic!("inverse {left_name} after {right_name} failed: {error:?}")
                });
            }
            let mut right_only = base.clone();
            apply(&mut right_only, right).unwrap();
            assert_eq!(
                left_then_right, right_only,
                "inverse of {left_name} must keep disjoint {right_name}"
            );
        }
    }
    assert!(
        checked >= 100,
        "only {checked} disjoint pairs were exercised"
    );
    println!("disjoint pair matrix: {checked} pairs, 0 failures");
}

#[cfg(feature = "schema")]
#[test]
fn op_schema_publishes_external_wire_shapes_only() {
    let schema = schemars::schema_for!(Op);
    let wire = serde_json::to_value(schema).unwrap().to_string();
    assert!(wire.contains("add_scene"));
    assert!(!wire.contains("restore_changes"));
}
