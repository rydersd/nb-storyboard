use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

use proptest::prelude::*;
use serde_json::{Map, Value, json};
use storyboard_core::{
    AgentAuthor, Author, ClipSource, Op, Pin, Position, Project, RefTarget, RenderMode, ShotSource,
    apply, compile_active, footprint::disjoint, render_panel, validate,
};

const SMALL: &str = include_str!("fixtures/small.json");
const OP_COUNT: usize = 40;

fn fixture() -> Project {
    serde_json::from_str(SMALL).expect("small fixture")
}

/// Builds a valid, structurally rich project while allowing proptest to vary topology, content,
/// and order. The fixed base ids keep failing cases readable while generated branches exercise
/// every object level.
fn generated_project(salt: &str, reverse: bool, shape: u8) -> Project {
    let mut document: Value = serde_json::from_str(SMALL).expect("small fixture json");
    let future = json!({"salt": salt, "values": [1, 2, 3]});
    let add_extra = |value: &mut Value, level: &str| {
        value
            .as_object_mut()
            .unwrap_or_else(|| panic!("{level} is an object"))
            .insert(format!("future_{level}"), future.clone());
    };

    document["title"] = json!(format!("Generated {salt}"));
    add_extra(&mut document, "project");
    add_extra(&mut document["format"], "format");
    add_extra(&mut document["layout"], "layout");
    add_extra(
        &mut document["layout"]["positions"]["shot:shot-1"],
        "position",
    );

    for scene in document["scenes"].as_array_mut().expect("scenes") {
        add_extra(scene, "scene");
        for shot in scene["shots"].as_array_mut().expect("shots") {
            shot["action"] = json!(format!("Action {salt}"));
            add_extra(shot, "shot");
            for take in shot["takes"].as_array_mut().expect("takes") {
                add_extra(take, "take");
                for panel in take["panels"].as_array_mut().expect("panels") {
                    add_extra(panel, "panel");
                }
            }
        }
    }

    document["scenes"]
        .as_array_mut()
        .expect("scenes")
        .push(json!({
            "id": "scene-removable",
            "title": format!("Removable {salt}"),
            "shots": [{
                "id": "shot-removable",
                "title": "Subtree",
                "duration": 2.0,
                "selected_take": "take-removable",
                "takes": [{
                    "id": "take-removable",
                    "name": "Nested",
                    "panels": [{
                        "id": "panel-removable",
                        "time": 0.0,
                        "layers": [{
                            "id": "layer-removable",
                            "type": "box",
                            "x": 1.0,
                            "y": 2.0,
                            "width": 10.0,
                            "height": 20.0,
                            "future_layer": future
                        }],
                        "future_panel": future
                    }],
                    "future_take": future
                }],
                "future_shot": future
            }],
            "future_scene": future
        }));

    for branch in 0..usize::from(shape % 3) {
        document["scenes"]
            .as_array_mut()
            .expect("scenes")
            .push(json!({
                "id": format!("scene-generated-{branch}"),
                "title": format!("Generated branch {branch} {salt}"),
                "shots": [{
                    "id": format!("shot-generated-{branch}"),
                    "title": format!("Generated shot {branch}"),
                    "duration": branch as f64 + 1.0,
                    "selected_take": format!("take-generated-{branch}"),
                    "takes": [{
                        "id": format!("take-generated-{branch}"),
                        "name": format!("Generated take {branch}"),
                        "panels": [{
                            "id": format!("panel-generated-{branch}"),
                            "time": 0.0,
                            "layers": [{
                                "id": format!("layer-generated-{branch}"),
                                "type": "box",
                                "x": branch as f64,
                                "y": branch as f64,
                                "width": 16.0,
                                "height": 9.0,
                                "future_layer": future
                            }],
                            "future_panel": future
                        }],
                        "future_take": future
                    }],
                    "future_shot": future
                }],
                "future_scene": future
            }));
    }

    let panel = &mut document["scenes"][0]["shots"][0]["takes"][0]["panels"][0];
    panel["layers"] = json!([
        {
            "id": "layer-image",
            "type": "image",
            "x": 0.0,
            "y": 0.0,
            "width": 120.0,
            "height": 80.0,
            "src": format!("sources/missing-{salt}.png"),
            "fit": "cover",
            "crop": {"x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0, "future_crop": future},
            "future_layer": future
        },
        {
            "id": "layer-text",
            "type": "text",
            "x": 10.0,
            "y": 10.0,
            "width": 200.0,
            "height": 80.0,
            "text": format!("Text {salt}"),
            "font_size": 24.0,
            "weight": "bold",
            "align": "center",
            "color": "white",
            "future_layer": future
        },
        {
            "id": "layer-solid",
            "type": "solid",
            "x": 0.0,
            "y": 0.0,
            "width": 20.0,
            "height": 20.0,
            "fill": "#123456",
            "future_layer": future
        },
        {
            "id": "layer-box",
            "type": "box",
            "x": 30.0,
            "y": 40.0,
            "width": 50.0,
            "height": 60.0,
            "future_layer": future
        }
    ]);
    panel["strokes"] = json!([{
        "color": "white",
        "width": 2.0,
        "points": [[1.0, 2.0], [3.0, 4.0]],
        "future_stroke": future
    }]);

    for cut in document["cuts"].as_array_mut().expect("cuts") {
        add_extra(cut, "cut");
        for clip in cut["clips"].as_array_mut().expect("clips") {
            add_extra(clip, "clip");
            add_extra(&mut clip["source"], "clip_source");
            if clip["source"].get("shot").is_some() {
                add_extra(&mut clip["source"]["shot"], "shot_source");
            } else {
                add_extra(&mut clip["source"]["cut"], "cut_source");
            }
        }
    }
    document["cuts"]
        .as_array_mut()
        .expect("cuts")
        .push(json!({
            "id": "cut-leaf",
            "name": format!("Leaf {salt}"),
            "clips": [{
                "id": "clip-leaf",
                "source": {"shot": {"shot": "shot-4", "future_shot_source": future}, "future_clip_source": future},
                "future_clip": future
            }],
            "future_cut": future
        }));

    document["stickies"] = json!([
        {"id":"sticky-none","text":"None","kind":"note","author":"human","pin":"none","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-scene","text":"Scene","kind":"todo","author":"human","pin":"scene:scene-1","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-shot","text":"Shot","kind":"question","author":{"agent":{"name":format!("agent-{salt}"),"future_agent":future},"future_author":future},"pin":"shot:shot-1","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-take","text":"Take","kind":"note","author":"human","pin":"take:shot-1/take-1","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-panel","text":"Panel","kind":"note","author":"human","pin":"panel:shot-1/take-1/panel-1","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-layer","text":"Layer","kind":"note","author":"human","pin":"layer:shot-1/take-1/panel-1/layer-box","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-clip","text":"Clip","kind":"note","author":"human","pin":"clip:cut-main/clip-1","created":"2026-11-07T00:00:00Z","future_sticky":future},
        {"id":"sticky-reply","text":format!("Reply {salt}"),"kind":"note","author":{"agent":{"name":format!("agent-{salt}"),"future_agent":future},"future_author":future},"pin":"none","reply_to":"sticky-none","created":"2026-11-07T00:00:01Z","future_sticky":future}
    ]);

    if reverse {
        document["scenes"].as_array_mut().expect("scenes").reverse();
        document["cuts"].as_array_mut().expect("cuts").reverse();
        document["stickies"]
            .as_array_mut()
            .expect("stickies")
            .reverse();
    }

    let project: Project = serde_json::from_value(document).expect("generated project");
    assert!(
        validate(&project).is_empty(),
        "generator produced invalid project: {:?}",
        validate(&project)
    );
    project
}

fn patch(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn agent(name: impl Into<String>) -> Author {
    Author::Agent {
        agent: AgentAuthor {
            name: name.into(),
            extra: Map::new(),
        },
        extra: Map::new(),
    }
}

fn generated_author(agent_authored: bool, salt: &str) -> Author {
    if agent_authored {
        agent(format!("agent-{salt}"))
    } else {
        Author::Human
    }
}

fn shot_source(shot: &str) -> ClipSource {
    ClipSource::Shot(ShotSource {
        shot: shot.into(),
        take: None,
        extra: Map::new(),
        source_extra: Map::new(),
    })
}

fn setup(project: &mut Project, op: Op) {
    apply(project, &op).unwrap_or_else(|error| panic!("law setup failed for {op:?}: {error:?}"));
}

fn nested_batch(mut op: Op, depth: usize) -> Op {
    for _ in 0..depth {
        op = Op::Batch { ops: vec![op] };
    }
    op
}

fn sequence_op(selector: u8, index: usize, salt: &str) -> Op {
    let changed = format!("sequence-{salt}-{index}");
    match selector % 8 {
        0 => Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!(changed))]),
        },
        1 => Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("action", json!(changed))]),
        },
        2 => Op::UpdateTake {
            shot: "shot-1".into(),
            take: "take-1".into(),
            patch: patch([("name", json!(changed))]),
        },
        3 => Op::UpdatePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            patch: patch([("title", json!(changed))]),
        },
        4 => Op::UpdateLayer {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            layer: "layer-box".into(),
            patch: patch([("label", json!(changed))]),
        },
        5 => Op::UpdateSticky {
            sticky: "sticky-none".into(),
            patch: patch([("text", json!(changed))]),
        },
        6 => Op::UpdateClip {
            cut: "cut-main".into(),
            clip: "clip-2".into(),
            patch: patch([("in", json!((index + 1) as u64))]),
        },
        _ => Op::MoveNode {
            node: "shot:shot-1".into(),
            position: Some(Position {
                x: index as f64,
                y: salt.len() as f64,
                extra: Map::from_iter([("future_position".into(), json!(salt))]),
            }),
        },
    }
}

fn invalid_sequence_op(index: usize) -> Op {
    Op::UpdateScene {
        scene: format!("missing-scene-{index}"),
        patch: patch([("title", json!("invalid"))]),
    }
}

/// Returns one applicable public operation for every public operation variant. Generated values
/// flow through the editable text and authorship fields, while fixed ids keep each case shrinkable.
fn generated_op_case(
    kind: usize,
    salt: &str,
    agent_authored: bool,
    reverse: bool,
    shape: u8,
) -> (&'static str, Project, Op) {
    let mut project = generated_project(salt, reverse, shape);
    let changed = format!("generated-{salt}");
    let case = match kind {
        0 => (
            "batch",
            Op::Batch {
                ops: vec![
                    Op::UpdateShot {
                        shot: "shot-1".into(),
                        patch: patch([("title", json!(changed))]),
                    },
                    Op::Batch {
                        ops: vec![Op::SetActiveCut { cut: None }],
                    },
                ],
            },
        ),
        1 => (
            "add_scene",
            Op::AddScene {
                id: Some("scene-generated".into()),
                title: changed,
                index: Some(1),
            },
        ),
        2 => {
            setup(
                &mut project,
                Op::AddScene {
                    id: Some("scene-generated".into()),
                    title: changed,
                    index: None,
                },
            );
            (
                "remove_scene",
                Op::RemoveScene {
                    scene: "scene-removable".into(),
                },
            )
        }
        3 => (
            "move_scene",
            Op::MoveScene {
                scene: "scene-2".into(),
                index: 0,
            },
        ),
        4 => (
            "update_scene",
            Op::UpdateScene {
                scene: "scene-1".into(),
                patch: patch([("title", json!(changed))]),
            },
        ),
        5 => (
            "add_shot",
            Op::AddShot {
                scene: "scene-1".into(),
                id: Some("shot-generated".into()),
                title: changed,
                index: Some(1),
            },
        ),
        6 => {
            setup(
                &mut project,
                Op::AddShot {
                    scene: "scene-removable".into(),
                    id: Some("shot-generated".into()),
                    title: changed,
                    index: None,
                },
            );
            (
                "remove_shot",
                Op::RemoveShot {
                    shot: "shot-removable".into(),
                },
            )
        }
        7 => (
            "move_shot",
            Op::MoveShot {
                shot: "shot-2".into(),
                index: 0,
            },
        ),
        8 => (
            "update_shot",
            Op::UpdateShot {
                shot: "shot-2".into(),
                patch: patch([("action", json!(changed))]),
            },
        ),
        9 => (
            "add_take",
            Op::AddTake {
                shot: "shot-2".into(),
                id: Some("take-generated".into()),
                name: changed,
                index: Some(0),
            },
        ),
        10 => (
            "remove_take",
            Op::RemoveTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
            },
        ),
        11 => (
            "move_take",
            Op::MoveTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
                index: 0,
            },
        ),
        12 => (
            "update_take",
            Op::UpdateTake {
                shot: "shot-1".into(),
                take: "take-1".into(),
                patch: patch([("name", json!(changed))]),
            },
        ),
        13 => (
            "select_take",
            Op::SelectTake {
                shot: "shot-1".into(),
                take: "take-2".into(),
            },
        ),
        14 => (
            "duplicate_take",
            Op::DuplicateTake {
                shot: "shot-1".into(),
                take: "take-1".into(),
                id: Some("take-generated".into()),
                index: Some(1),
            },
        ),
        15 => (
            "add_panel",
            Op::AddPanel {
                shot: "shot-2".into(),
                take: "take-3".into(),
                id: Some("panel-generated".into()),
                time: Some(0.5),
                index: Some(1),
            },
        ),
        16 | 17 => {
            setup(
                &mut project,
                Op::AddPanel {
                    shot: "shot-1".into(),
                    take: "take-1".into(),
                    id: Some("panel-generated".into()),
                    time: Some(1.0),
                    index: Some(1),
                },
            );
            if kind == 16 {
                (
                    "remove_panel",
                    Op::RemovePanel {
                        shot: "shot-1".into(),
                        take: "take-1".into(),
                        panel: "panel-generated".into(),
                    },
                )
            } else {
                (
                    "move_panel",
                    Op::MovePanel {
                        shot: "shot-1".into(),
                        take: "take-1".into(),
                        panel: "panel-generated".into(),
                        index: 0,
                    },
                )
            }
        }
        18 => (
            "update_panel",
            Op::UpdatePanel {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                patch: patch([("title", json!(changed))]),
            },
        ),
        19 => (
            "add_layer",
            Op::AddLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                id: Some("layer-generated".into()),
                layer_type: "box".into(),
                fields: Map::new(),
                index: Some(0),
            },
        ),
        20 | 21 => {
            setup(
                &mut project,
                Op::AddLayer {
                    shot: "shot-1".into(),
                    take: "take-1".into(),
                    panel: "panel-1".into(),
                    id: Some("layer-generated".into()),
                    layer_type: "box".into(),
                    fields: Map::new(),
                    index: Some(1),
                },
            );
            if kind == 20 {
                (
                    "remove_layer",
                    Op::RemoveLayer {
                        shot: "shot-1".into(),
                        take: "take-1".into(),
                        panel: "panel-1".into(),
                        layer: "layer-generated".into(),
                    },
                )
            } else {
                (
                    "move_layer",
                    Op::MoveLayer {
                        shot: "shot-1".into(),
                        take: "take-1".into(),
                        panel: "panel-1".into(),
                        layer: "layer-generated".into(),
                        index: 0,
                    },
                )
            }
        }
        22 => (
            "update_layer",
            Op::UpdateLayer {
                shot: "shot-1".into(),
                take: "take-1".into(),
                panel: "panel-1".into(),
                layer: "layer-box".into(),
                patch: patch([("label", json!(changed))]),
            },
        ),
        23 => (
            "add_sticky",
            Op::AddSticky {
                id: Some("sticky-generated".into()),
                text: changed,
                kind: "note".into(),
                author: generated_author(agent_authored, salt),
                pin: Pin::None,
                created: "2026-11-07T00:00:01Z".into(),
            },
        ),
        24 => (
            "remove_sticky",
            Op::RemoveSticky {
                sticky: "sticky-scene".into(),
            },
        ),
        25 => {
            setup(
                &mut project,
                Op::AddSticky {
                    id: Some("sticky-generated".into()),
                    text: changed,
                    kind: "note".into(),
                    author: generated_author(agent_authored, salt),
                    pin: Pin::None,
                    created: "2026-11-07T00:00:01Z".into(),
                },
            );
            (
                "move_sticky",
                Op::MoveSticky {
                    sticky: "sticky-generated".into(),
                    index: 0,
                },
            )
        }
        26 => (
            "update_sticky",
            Op::UpdateSticky {
                sticky: "sticky-none".into(),
                patch: patch([("text", json!(changed))]),
            },
        ),
        27 => (
            "add_clip",
            Op::AddClip {
                cut: "cut-alt".into(),
                id: Some("clip-generated".into()),
                source: shot_source("shot-2"),
                index: Some(0),
            },
        ),
        28 => (
            "remove_clip",
            Op::RemoveClip {
                cut: "cut-main".into(),
                clip: "clip-1".into(),
            },
        ),
        29 => (
            "reorder_clip",
            Op::ReorderClip {
                cut: "cut-main".into(),
                clip: "clip-2".into(),
                index: 0,
            },
        ),
        30 => (
            "update_clip",
            Op::UpdateClip {
                cut: "cut-main".into(),
                clip: "clip-2".into(),
                patch: patch([("source", json!({"cut": {"cut": "cut-leaf"}}))]),
            },
        ),
        31 => (
            "add_cut",
            Op::AddCut {
                id: Some("cut-generated".into()),
                name: changed,
                index: Some(1),
            },
        ),
        32 => {
            setup(
                &mut project,
                Op::AddCut {
                    id: Some("cut-generated".into()),
                    name: changed,
                    index: None,
                },
            );
            (
                "remove_cut",
                Op::RemoveCut {
                    cut: "cut-generated".into(),
                },
            )
        }
        33 => (
            "set_active_cut",
            Op::SetActiveCut {
                cut: Some("cut-alt".into()),
            },
        ),
        34 => (
            "move_shot_between_scenes",
            Op::MoveShotBetweenScenes {
                shot: "shot-2".into(),
                scene: "scene-2".into(),
                index: 1,
            },
        ),
        35 => (
            "add_ref",
            Op::AddRef {
                target: RefTarget::Shot {
                    shot: "shot-1".into(),
                },
                reference: format!("sources/{salt}.png"),
                index: Some(0),
            },
        ),
        36 => {
            setup(
                &mut project,
                Op::AddRef {
                    target: RefTarget::Shot {
                        shot: "shot-1".into(),
                    },
                    reference: format!("sources/{salt}.png"),
                    index: Some(0),
                },
            );
            (
                "remove_ref",
                Op::RemoveRef {
                    target: RefTarget::Shot {
                        shot: "shot-1".into(),
                    },
                    reference: format!("sources/{salt}.png"),
                },
            )
        }
        37 => (
            "resolve_sticky",
            Op::ResolveSticky {
                sticky: "sticky-none".into(),
            },
        ),
        38 => (
            "reply_sticky",
            Op::ReplySticky {
                sticky: "sticky-none".into(),
                id: Some("sticky-generated".into()),
                text: changed,
                kind: "note".into(),
                author: generated_author(agent_authored, salt),
                created: "2026-11-07T00:00:02Z".into(),
            },
        ),
        39 => (
            "move_node",
            Op::MoveNode {
                node: "shot:shot-2".into(),
                position: Some(Position {
                    x: salt.len() as f64,
                    y: 42.0,
                    extra: Map::new(),
                }),
            },
        ),
        _ => unreachable!("all generated operation cases are enumerated"),
    };
    (case.0, project, case.1)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn law_inverse(
        salt in "[A-Za-z0-9]{1,12}",
        agent_authored in any::<bool>(),
        reverse in any::<bool>(),
        shape in any::<u8>(),
        selectors in prop::collection::vec(any::<u8>(), 1..9),
        depth in 1usize..4,
    ) {
        for kind in 0..OP_COUNT {
            let (name, mut project, op) = generated_op_case(kind, &salt, agent_authored, reverse, shape);
            let original = project.clone();
            let applied = apply(&mut project, &op)
                .unwrap_or_else(|error| panic!("generated {name} failed: {error:?}"));
            for inverse in applied.inverse {
                apply(&mut project, &inverse)
                    .unwrap_or_else(|error| panic!("inverse for {name} failed: {error:?}"));
            }
            prop_assert_eq!(&project, &original, "{}", name);
        }

        let mut project = generated_project(&salt, reverse, shape);
        let original = project.clone();
        let mut inverse_groups = Vec::new();
        for (index, selector) in selectors.iter().copied().enumerate() {
            if index % 3 == 1 {
                let before_invalid = project.clone();
                prop_assert!(apply(&mut project, &invalid_sequence_op(index)).is_err());
                prop_assert_eq!(&project, &before_invalid, "invalid op was not atomic");
            }
            let op = nested_batch(sequence_op(selector, index, &salt), depth);
            let applied = apply(&mut project, &op)
                .unwrap_or_else(|error| panic!("sequence step {index} failed: {error:?}"));
            inverse_groups.push(applied.inverse);
        }
        for group in inverse_groups.into_iter().rev() {
            for inverse in group {
                apply(&mut project, &inverse).expect("sequence inverse");
            }
        }
        prop_assert_eq!(project, original, "generated sequence did not invert");
    }

    #[test]
    fn law_validity(
        salt in "[A-Za-z0-9]{1,12}",
        agent_authored in any::<bool>(),
        reverse in any::<bool>(),
        shape in any::<u8>(),
        selectors in prop::collection::vec(any::<u8>(), 1..9),
        depth in 1usize..4,
    ) {
        for kind in 0..OP_COUNT {
            let (name, mut project, op) = generated_op_case(kind, &salt, agent_authored, reverse, shape);
            apply(&mut project, &op)
                .unwrap_or_else(|error| panic!("generated {name} failed: {error:?}"));
            prop_assert!(validate(&project).is_empty(), "{} left an invalid project", name);
        }

        let mut project = generated_project(&salt, reverse, shape);
        let round_trip: Project = serde_json::from_value(
            serde_json::to_value(&project).expect("serialize generated project")
        ).expect("deserialize generated project");
        prop_assert_eq!(&round_trip, &project, "unknown fields did not round trip");
        for (index, selector) in selectors.iter().copied().enumerate() {
            let op = nested_batch(sequence_op(selector, index, &salt), depth);
            apply(&mut project, &op).expect("generated sequence op");
            prop_assert!(validate(&project).is_empty(), "sequence step {index} invalid");
            let before_invalid = project.clone();
            prop_assert!(apply(&mut project, &invalid_sequence_op(index)).is_err());
            prop_assert_eq!(&project, &before_invalid);
        }
    }

    #[test]
    fn law_drawable(
        title in "[A-Za-z0-9 ]{1,20}",
        color in prop::sample::select(vec!["#000000", "#123456", "white", "red"]),
        reverse in any::<bool>(),
        shape in any::<u8>(),
    ) {
        let mut project = generated_project(&title.replace(' ', "x"), reverse, shape);
        apply(&mut project, &Op::UpdatePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            patch: patch([("title", json!(title)), ("background", json!(color))]),
        }).expect("generated drawable edit");
        prop_assert!(validate(&project).is_empty());
        let root = tempfile::tempdir().expect("render root");
        let mut rendered_panels = 0usize;
        for scene in &project.scenes {
            for shot in &scene.shots {
                for take in &shot.takes {
                    for panel in &take.panels {
                        let rendered = render_panel(
                            &project,
                            root.path(),
                            &shot.id,
                            &take.id,
                            &panel.id,
                            64,
                            RenderMode::Stage,
                        );
                        prop_assert!(rendered.is_ok(), "accepted panel failed to render: {rendered:?}");
                        rendered_panels += 1;
                    }
                }
            }
        }
        prop_assert!(rendered_panels > 1, "drawable law rendered only one panel");
    }

    #[test]
    fn law_order_independence(left in "[A-Za-z0-9 ]{1,20}", right in "[A-Za-z0-9 ]{1,20}") {
        let first = Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!(left))]),
        };
        let second = Op::UpdateScene {
            scene: "scene-2".into(),
            patch: patch([("title", json!(right))]),
        };
        let mut probe = generated_project(&left.replace(' ', "x"), false, 0);
        let left_footprints = apply(&mut probe, &first).expect("left edit").footprints;
        let mut probe = generated_project(&left.replace(' ', "x"), false, 0);
        let right_footprints = apply(&mut probe, &second).expect("right edit").footprints;
        prop_assert!(disjoint(&left_footprints, &right_footprints));
        let overlapping = Op::UpdateScene {
            scene: "scene-1".into(),
            patch: patch([("title", json!(right))]),
        };
        let mut probe = generated_project(&left.replace(' ', "x"), false, 0);
        let overlapping_footprints = apply(&mut probe, &overlapping)
            .expect("overlapping edit")
            .footprints;
        prop_assert!(!disjoint(&left_footprints, &overlapping_footprints));

        let mut left_then_right = generated_project(&left.replace(' ', "x"), false, 0);
        apply(&mut left_then_right, &first).expect("first edit");
        apply(&mut left_then_right, &second).expect("second edit");
        let mut right_then_left = generated_project(&left.replace(' ', "x"), false, 0);
        apply(&mut right_then_left, &second).expect("second edit");
        apply(&mut right_then_left, &first).expect("first edit");
        prop_assert_eq!(left_then_right, right_then_left);
    }

    #[test]
    fn law_determinism(title in "[A-Za-z0-9 ]{1,20}") {
        let mut project = generated_project(&title.replace(' ', "x"), false, 0);
        apply(&mut project, &Op::UpdateShot {
            shot: "shot-1".into(),
            patch: patch([("title", json!(title))]),
        }).expect("generated deterministic edit");
        let first_compile = compile_active(&project).expect("first compile");
        let second_compile = compile_active(&project).expect("second compile");
        prop_assert_eq!(first_compile, second_compile);

        let root = tempfile::tempdir().expect("render root");
        let first_render = render_panel(&project, root.path(), "shot-1", "take-1", "panel-1", 64, RenderMode::Stage).expect("first render");
        let second_render = render_panel(&project, root.path(), "shot-1", "take-1", "panel-1", 64, RenderMode::Stage).expect("second render");
        prop_assert_eq!(first_render, second_render);
    }
}

#[test]
fn law_determinism_cycle_worker() {
    if std::env::var_os("NB_LAW_CYCLE_WORKER").is_none() {
        return;
    }
    let mut project = fixture();
    project.cuts[1].clips[0].source = ClipSource::Cut(storyboard_core::CutSource {
        cut: "cut-main".into(),
        extra: Map::new(),
        source_extra: Map::new(),
    });
    assert!(compile_active(&project).is_err(), "cyclic cut compiled");
}

#[test]
fn law_determinism_cyclic_compile_terminates() {
    let executable = std::env::current_exe().expect("current law test executable");
    let mut child = Command::new(executable)
        .arg("law_determinism_cycle_worker")
        .arg("--exact")
        .arg("--nocapture")
        .env("NB_LAW_CYCLE_WORKER", "1")
        .spawn()
        .expect("spawn cyclic compile worker");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait().expect("poll cyclic compile worker") {
            assert!(status.success(), "cyclic compile worker failed: {status}");
            break;
        }
        if Instant::now() >= deadline {
            child.kill().expect("kill non-terminating compile worker");
            let _ = child.wait();
            panic!("cyclic cut compilation did not terminate within two seconds");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn law_round_trip_keeps_sticky_unknown_fields() {
    let mut project = generated_project("roundtrip", false, 0);
    let unknown = json!({"nested": [1, 2, 3]});
    project.stickies[0]
        .extra
        .insert("future_direct_sticky".into(), unknown.clone());

    let wire = serde_json::to_value(&project).expect("serialize project with sticky extra");
    assert_eq!(wire["stickies"][0]["future_direct_sticky"], unknown);
    let rewritten: Project = serde_json::from_value(wire).expect("deserialize sticky extra");
    assert_eq!(rewritten, project);
}
