use serde_json::{Map, Value, json};
use storyboard_core::{
    Author, ClipSource, Op, Pin, Position, Project, RefTarget, ShotSource, apply,
    footprint::{disjoint, overlaps},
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

fn assert_inverts(op: Op) {
    let mut project = fixture();
    let original = project.clone();
    let applied = apply(&mut project, &op).expect("operation applies");
    for inverse in applied.inverse {
        apply(&mut project, &inverse).expect("inverse applies");
    }
    assert_eq!(project, original, "{op:?} must invert exactly");
}

macro_rules! inverse_tests {
    ($($name:ident: $op:expr;)+) => {$(
        #[test]
        fn $name() { assert_inverts($op); }
    )+};
}

inverse_tests! {
    op_batch_inverts: Op::Batch { ops: vec![
        Op::AddScene { id: None, title: "New scene".into(), index: None },
        Op::SetActiveCut { cut: None },
    ] };
    op_add_scene_inverts: Op::AddScene { id: None, title: "New scene".into(), index: None };
    op_move_scene_inverts: Op::MoveScene { scene: "scene-2".into(), index: 0 };
    op_update_scene_inverts: Op::UpdateScene { scene: "scene-1".into(), patch: patch([("title", json!("Changed"))]) };
    op_add_shot_inverts: Op::AddShot { scene: "scene-1".into(), id: None, title: "New shot".into(), index: None };
    op_remove_shot_inverts: Op::RemoveShot { shot: "shot-2".into() };
    op_move_shot_inverts: Op::MoveShot { shot: "shot-2".into(), index: 0 };
    op_update_shot_inverts: Op::UpdateShot { shot: "shot-2".into(), patch: patch([("action", json!("Changed"))]) };
    op_add_take_inverts: Op::AddTake { shot: "shot-2".into(), id: None, name: "Alternate".into(), index: None };
    op_remove_take_inverts: Op::RemoveTake { shot: "shot-1".into(), take: "take-2".into() };
    op_move_take_inverts: Op::MoveTake { shot: "shot-1".into(), take: "take-2".into(), index: 0 };
    op_update_take_inverts: Op::UpdateTake { shot: "shot-1".into(), take: "take-1".into(), patch: patch([("name", json!("Changed"))]) };
    op_select_take_inverts: Op::SelectTake { shot: "shot-1".into(), take: "take-2".into() };
    op_duplicate_take_inverts: Op::DuplicateTake { shot: "shot-1".into(), take: "take-1".into(), id: None, index: None };
    op_add_panel_inverts: Op::AddPanel { shot: "shot-2".into(), take: "take-3".into(), id: None, time: 0.5, index: None };
    op_remove_panel_inverts: Op::RemovePanel { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into() };
    op_move_panel_inverts: Op::MovePanel { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), index: 0 };
    op_update_panel_inverts: Op::UpdatePanel { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), patch: patch([("title", json!("Changed"))]) };
    op_add_layer_inverts: Op::AddLayer { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), id: None, layer_type: "box".into(), index: None };
    op_remove_layer_inverts: Op::RemoveLayer { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), layer: "layer-1".into() };
    op_move_layer_inverts: Op::MoveLayer { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), layer: "layer-1".into(), index: 0 };
    op_update_layer_inverts: Op::UpdateLayer { shot: "shot-1".into(), take: "take-1".into(), panel: "panel-1".into(), layer: "layer-1".into(), patch: patch([("label", json!("Changed"))]) };
    op_add_sticky_inverts: Op::AddSticky { id: None, text: "Note".into(), kind: "note".into(), author: Author::Human, pin: Pin::None };
    op_remove_sticky_inverts: Op::RemoveSticky { sticky: "sticky-1".into() };
    op_move_sticky_inverts: Op::MoveSticky { sticky: "sticky-1".into(), index: 0 };
    op_update_sticky_inverts: Op::UpdateSticky { sticky: "sticky-1".into(), patch: patch([("text", json!("Changed"))]) };
    op_add_clip_inverts: Op::AddClip { cut: "cut-alt".into(), id: None, source: ClipSource::Shot(ShotSource { shot: "shot-2".into(), take: None, extra: Map::new(), source_extra: Map::new() }), index: None };
    op_remove_clip_inverts: Op::RemoveClip { cut: "cut-main".into(), clip: "clip-1".into() };
    op_reorder_clip_inverts: Op::ReorderClip { cut: "cut-main".into(), clip: "clip-2".into(), index: 0 };
    op_update_clip_inverts: Op::UpdateClip { cut: "cut-main".into(), clip: "clip-1".into(), patch: patch([("in", json!(1))]) };
    op_add_cut_inverts: Op::AddCut { id: None, name: "New cut".into(), index: None };
    op_remove_cut_inverts: Op::RemoveCut { cut: "cut-main".into() };
    op_set_active_cut_inverts: Op::SetActiveCut { cut: Some("cut-alt".into()) };
    op_move_shot_between_scenes_inverts: Op::MoveShotBetweenScenes { shot: "shot-2".into(), scene: "scene-2".into(), index: 1 };
    op_add_ref_inverts: Op::AddRef { target: RefTarget::Shot { shot: "shot-1".into() }, reference: "refs/door.png".into(), index: None };
    op_resolve_sticky_inverts: Op::ResolveSticky { sticky: "sticky-1".into() };
    op_reply_sticky_inverts: Op::ReplySticky { sticky: "sticky-1".into(), id: None, text: "Reply".into(), kind: "note".into(), author: Author::Human };
    op_move_node_inverts: Op::MoveNode { node: "shot-1".into(), position: Some(Position { x: 50.0, y: 60.0, extra: Map::new() }) };
}

#[test]
fn op_remove_scene_inverts() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::AddScene {
            id: Some("scene-extra".into()),
            title: "Extra".into(),
            index: None,
        },
    )
    .unwrap();
    let original = project.clone();
    let applied = apply(
        &mut project,
        &Op::RemoveScene {
            scene: "scene-extra".into(),
        },
    )
    .unwrap();
    for inverse in applied.inverse {
        apply(&mut project, &inverse).unwrap();
    }
    assert_eq!(project, original);
}

#[test]
fn op_remove_ref_inverts() {
    let mut project = fixture();
    let target = RefTarget::Shot {
        shot: "shot-1".into(),
    };
    apply(
        &mut project,
        &Op::AddRef {
            target: target.clone(),
            reference: "refs/old.png".into(),
            index: None,
        },
    )
    .unwrap();
    let original = project.clone();
    let applied = apply(
        &mut project,
        &Op::RemoveRef {
            target,
            reference: "refs/old.png".into(),
        },
    )
    .unwrap();
    for inverse in applied.inverse {
        apply(&mut project, &inverse).unwrap();
    }
    assert_eq!(project, original);
}

#[test]
fn op_patch_rejects_unknown_field() {
    let mut project = fixture();
    let error = apply(
        &mut project,
        &Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("future", json!(true))]),
        },
    )
    .expect_err("unknown patches must be rejected");
    assert!(error.valid.contains(&"title".to_owned()));
}

#[test]
fn op_new_shot_has_take_and_panel() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::AddShot {
            scene: "scene-1".into(),
            id: None,
            title: "New".into(),
            index: None,
        },
    )
    .unwrap();
    let shot = project.scenes[0].shots.last().unwrap();
    assert_eq!(shot.takes.len(), 1);
    assert_eq!(shot.takes[0].panels.len(), 1);
    assert_eq!(shot.selected_take, shot.takes[0].id);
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
    assert!(error.message.contains("Main"));
}

#[test]
fn op_remove_selected_take_reselects() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::SelectTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
    )
    .unwrap();
    apply(
        &mut project,
        &Op::RemoveTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
    )
    .unwrap();
    assert_eq!(project.scenes[0].shots[0].selected_take, "take-1");
}

#[test]
fn op_remove_unpins_and_reports() {
    let mut project = fixture();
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
fn footprint_remove_touches_only_pinned_stickies() {
    let mut project = fixture();
    project.stickies.push(storyboard_core::Sticky {
        id: "sticky-2".into(),
        text: "elsewhere".into(),
        kind: "note".into(),
        author: Author::Human,
        pin: Pin::Shot("shot-2".into()),
        reply_to: None,
        resolved: false,
        created: "2026-11-07T00:00:00Z".into(),
        extra: Map::new(),
    });
    let applied = apply(
        &mut project,
        &Op::RemovePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
        },
    )
    .unwrap();
    assert!(applied.footprints.contains(&"sticky/sticky-1".to_owned()));
    assert!(!applied.footprints.contains(&"sticky/sticky-2".to_owned()));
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
fn op_json_round_trips_every_public_variant_and_nested_batches() {
    let ops = vec![
        Op::AddScene {
            id: Some("scene-new".into()),
            title: "New".into(),
            index: Some(0),
        },
        Op::RemoveScene {
            scene: "scene-1".into(),
        },
        Op::MoveScene {
            scene: "scene-1".into(),
            index: 1,
        },
        Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!("Changed"))]),
        },
        Op::AddShot {
            scene: "scene-1".into(),
            id: Some("shot-new".into()),
            title: "New".into(),
            index: Some(0),
        },
        Op::RemoveShot {
            shot: "shot-2".into(),
        },
        Op::MoveShot {
            shot: "shot-2".into(),
            index: 0,
        },
        Op::UpdateShot {
            shot: "shot-2".into(),
            patch: patch([("title", json!("Changed"))]),
        },
        Op::AddTake {
            shot: "shot-2".into(),
            id: Some("take-new".into()),
            name: "New".into(),
            index: Some(0),
        },
        Op::RemoveTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
        Op::MoveTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
            index: 0,
        },
        Op::UpdateTake {
            shot: "shot-1".into(),
            take: "take-1".into(),
            patch: patch([("name", json!("Changed"))]),
        },
        Op::SelectTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
        Op::DuplicateTake {
            shot: "shot-1".into(),
            take: "take-1".into(),
            id: Some("take-copy".into()),
            index: Some(0),
        },
        Op::AddPanel {
            shot: "shot-2".into(),
            take: "take-3".into(),
            id: Some("panel-new".into()),
            time: 0.5,
            index: Some(0),
        },
        Op::RemovePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
        },
        Op::MovePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            index: 0,
        },
        Op::UpdatePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            patch: patch([("title", json!("Changed"))]),
        },
        Op::AddLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            id: Some("layer-new".into()),
            layer_type: "box".into(),
            index: Some(0),
        },
        Op::RemoveLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            layer: "layer-1".into(),
        },
        Op::MoveLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            layer: "layer-1".into(),
            index: 0,
        },
        Op::UpdateLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            layer: "layer-1".into(),
            patch: patch([("label", json!("Changed"))]),
        },
        Op::AddSticky {
            id: Some("sticky-new".into()),
            text: "Note".into(),
            kind: "note".into(),
            author: Author::Human,
            pin: Pin::None,
        },
        Op::RemoveSticky {
            sticky: "sticky-1".into(),
        },
        Op::MoveSticky {
            sticky: "sticky-1".into(),
            index: 0,
        },
        Op::UpdateSticky {
            sticky: "sticky-1".into(),
            patch: patch([("text", json!("Changed"))]),
        },
        Op::AddClip {
            cut: "cut-alt".into(),
            id: Some("clip-new".into()),
            source: ClipSource::Shot(ShotSource {
                shot: "shot-2".into(),
                take: None,
                extra: Map::new(),
                source_extra: Map::new(),
            }),
            index: Some(0),
        },
        Op::RemoveClip {
            cut: "cut-main".into(),
            clip: "clip-1".into(),
        },
        Op::ReorderClip {
            cut: "cut-main".into(),
            clip: "clip-2".into(),
            index: 0,
        },
        Op::UpdateClip {
            cut: "cut-main".into(),
            clip: "clip-1".into(),
            patch: patch([("in", json!(1))]),
        },
        Op::AddCut {
            id: Some("cut-new".into()),
            name: "New".into(),
            index: Some(0),
        },
        Op::RemoveCut {
            cut: "cut-main".into(),
        },
        Op::SetActiveCut {
            cut: Some("cut-alt".into()),
        },
        Op::MoveShotBetweenScenes {
            shot: "shot-2".into(),
            scene: "scene-2".into(),
            index: 1,
        },
        Op::AddRef {
            target: RefTarget::Shot {
                shot: "shot-1".into(),
            },
            reference: "refs/new.png".into(),
            index: Some(0),
        },
        Op::RemoveRef {
            target: RefTarget::Shot {
                shot: "shot-1".into(),
            },
            reference: "refs/old.png".into(),
        },
        Op::ResolveSticky {
            sticky: "sticky-1".into(),
        },
        Op::ReplySticky {
            sticky: "sticky-1".into(),
            id: Some("sticky-reply".into()),
            text: "Reply".into(),
            kind: "note".into(),
            author: Author::Human,
        },
        Op::MoveNode {
            node: "shot-1".into(),
            position: Some(Position {
                x: 1.0,
                y: 2.0,
                extra: Map::new(),
            }),
        },
        Op::Batch {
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
    ];
    for op in ops {
        let wire = serde_json::to_string(&op).expect("each operation serializes");
        let decoded: Op = serde_json::from_str(&wire).expect("each operation deserializes");
        assert_eq!(decoded, op, "{wire}");
    }
}

#[test]
fn op_json_round_trips_inverse_and_applies_identically() {
    let op = Op::Batch {
        ops: vec![
            Op::UpdateShot {
                shot: "shot-1".into(),
                patch: patch([("title", json!("Changed"))]),
            },
            Op::SelectTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
            },
        ],
    };
    let mut direct = fixture();
    let mut decoded = direct.clone();
    let applied = apply(&mut direct, &op).expect("the direct op applies");
    let wire = serde_json::to_string(&op).expect("operation serializes");
    apply(
        &mut decoded,
        &serde_json::from_str(&wire).expect("operation deserializes"),
    )
    .expect("the decoded operation applies");
    assert_eq!(decoded, direct);
    for inverse in applied.inverse {
        let wire = serde_json::to_string(&inverse).expect("inverse serializes");
        let inverse: Op = serde_json::from_str(&wire).expect("inverse deserializes");
        apply(&mut direct, &inverse).expect("decoded inverse applies");
    }
    assert_eq!(direct, fixture());
}

#[test]
fn op_inverse_is_scoped_and_keeps_later_disjoint_change() {
    let mut project = fixture();
    let a = apply(
        &mut project,
        &Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("title", json!("A"))]),
        },
    )
    .expect("A applies");
    apply(
        &mut project,
        &Op::UpdateShot {
            shot: "shot-2".into(),
            patch: patch([("title", json!("B"))]),
        },
    )
    .expect("B applies");
    for inverse in a.inverse {
        apply(&mut project, &inverse).expect("A inverse applies after B");
    }
    assert_eq!(project.scenes[0].shots[0].title, "Door");
    assert_eq!(project.scenes[0].shots[1].title, "B");
}

#[test]
fn footprint_disjoint_pairs_commute_on_fixture() {
    let operations = vec![
        Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("title", json!("A"))]),
        },
        Op::UpdateShot {
            shot: "shot-2".into(),
            patch: patch([("title", json!("B"))]),
        },
        Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!("S"))]),
        },
        Op::UpdatePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            patch: patch([("title", json!("P"))]),
        },
        Op::UpdateLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            layer: "layer-1".into(),
            patch: patch([("label", json!("L"))]),
        },
        Op::UpdateSticky {
            sticky: "sticky-1".into(),
            patch: patch([("text", json!("N"))]),
        },
        Op::MoveNode {
            node: "shot-1".into(),
            position: Some(Position {
                x: 99.0,
                y: 98.0,
                extra: Map::new(),
            }),
        },
    ];
    for left in &operations {
        for right in &operations {
            let mut left_only = fixture();
            let left_effect = apply(&mut left_only, left).expect("left applies");
            let mut right_only = fixture();
            let right_effect = apply(&mut right_only, right).expect("right applies");
            if disjoint(&left_effect.footprints, &right_effect.footprints) {
                let mut left_then_right = fixture();
                apply(&mut left_then_right, left).expect("left then right: left applies");
                apply(&mut left_then_right, right).expect("left then right: right applies");
                let mut right_then_left = fixture();
                apply(&mut right_then_left, right).expect("right then left: right applies");
                apply(&mut right_then_left, left).expect("right then left: left applies");
                assert_eq!(left_then_right, right_then_left, "{left:?} and {right:?}");
            }
        }
    }
}

#[test]
fn footprints_are_hierarchical_and_claim_dependencies() {
    assert!(overlaps(
        "shot/H/take/T",
        "shot/H/take/T/panel/P/field/title"
    ));
    assert!(!overlaps("shot/H", "shot/H2"));
    let mut project = fixture();
    let remove_take = apply(
        &mut project,
        &Op::RemoveTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
    )
    .expect("remove take applies");
    let mut project = fixture();
    let select_take = apply(
        &mut project,
        &Op::SelectTake {
            shot: "shot-1".into(),
            take: "take-2".into(),
        },
    )
    .expect("select take applies");
    assert!(!disjoint(&remove_take.footprints, &select_take.footprints));
}

#[test]
fn add_ids_are_reported_and_same_kind_adds_overlap() {
    let mut project = fixture();
    let first = apply(
        &mut project,
        &Op::AddScene {
            id: None,
            title: "One".into(),
            index: None,
        },
    )
    .expect("first add applies");
    let mut other = fixture();
    let second = apply(
        &mut other,
        &Op::AddScene {
            id: None,
            title: "Two".into(),
            index: None,
        },
    )
    .expect("second add applies");
    assert_eq!(first.created_ids, ["scene-3"]);
    assert!(!disjoint(&first.footprints, &second.footprints));
}

#[test]
fn move_node_preserves_position_unknown_fields_and_rejects_unknown_nodes() {
    let mut project = fixture();
    project
        .layout
        .positions
        .get_mut("shot-1")
        .unwrap()
        .extra
        .insert("future".into(), json!(true));
    apply(
        &mut project,
        &Op::MoveNode {
            node: "shot-1".into(),
            position: Some(Position {
                x: 77.0,
                y: 88.0,
                extra: Map::new(),
            }),
        },
    )
    .expect("known node moves");
    assert_eq!(
        project.layout.positions["shot-1"].extra["future"],
        json!(true)
    );
    assert!(
        apply(
            &mut project,
            &Op::MoveNode {
                node: "missing".into(),
                position: None
            }
        )
        .is_err()
    );
}

#[test]
fn add_layer_defaults_are_valid_for_every_type() {
    for (layer_type, patch) in [
        ("box", patch([])),
        ("solid", patch([])),
        ("image", patch([("src", json!("refs/image.png"))])),
        ("text", patch([("text", json!("Hello"))])),
    ] {
        let mut project = fixture();
        apply(
            &mut project,
            &Op::AddLayer {
                shot: "shot-2".into(),
                take: "take-3".into(),
                panel: "panel-3".into(),
                id: None,
                layer_type: layer_type.into(),
                index: None,
            },
        )
        .expect("layer type should add with its required data");
        let layer = project.scenes[0].shots[1].takes[0].panels[0]
            .layers
            .last()
            .unwrap()
            .id
            .clone();
        if !patch.is_empty() {
            apply(
                &mut project,
                &Op::UpdateLayer {
                    shot: "shot-2".into(),
                    take: "take-3".into(),
                    panel: "panel-3".into(),
                    layer,
                    patch,
                },
            )
            .expect("required layer data applies");
        }
    }
}

#[cfg(feature = "schema")]
#[test]
fn op_schema_publishes_external_wire_shapes_only() {
    let schema = schemars::schema_for!(Op);
    let value = serde_json::to_value(schema).unwrap();
    let wire = value.to_string();
    assert!(wire.contains("add_scene"));
    assert!(!wire.contains("RestoreProject"));
}
