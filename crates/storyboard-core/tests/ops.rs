use serde_json::{Map, Value, json};
use storyboard_core::{
    Author, ClipSource, Op, Pin, Position, Project, RefTarget, ShotSource, apply,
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
