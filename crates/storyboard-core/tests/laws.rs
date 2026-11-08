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

/// Returns one applicable public operation for every public operation variant. Generated values
/// flow through the editable text and authorship fields, while fixed ids keep each case shrinkable.
fn generated_op_case(kind: usize, salt: &str, agent_authored: bool) -> (&'static str, Project, Op) {
    let mut project = fixture();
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
                    scene: "scene-generated".into(),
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
                    scene: "scene-1".into(),
                    id: Some("shot-generated".into()),
                    title: changed,
                    index: None,
                },
            );
            (
                "remove_shot",
                Op::RemoveShot {
                    shot: "shot-generated".into(),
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
                layer: "layer-1".into(),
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
                sticky: "sticky-1".into(),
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
                sticky: "sticky-1".into(),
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
                clip: "clip-1".into(),
                patch: patch([("in", json!(1)), ("out", json!(12)), ("slot", json!(14))]),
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
                sticky: "sticky-1".into(),
            },
        ),
        38 => (
            "reply_sticky",
            Op::ReplySticky {
                sticky: "sticky-1".into(),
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
    fn law_inverse(salt in "[A-Za-z0-9]{1,12}", agent_authored in any::<bool>()) {
        for kind in 0..OP_COUNT {
            let (name, mut project, op) = generated_op_case(kind, &salt, agent_authored);
            let original = project.clone();
            let applied = apply(&mut project, &op)
                .unwrap_or_else(|error| panic!("generated {name} failed: {error:?}"));
            for inverse in applied.inverse {
                apply(&mut project, &inverse)
                    .unwrap_or_else(|error| panic!("inverse for {name} failed: {error:?}"));
            }
            prop_assert_eq!(&project, &original, "{}", name);
        }
    }

    #[test]
    fn law_validity(salt in "[A-Za-z0-9]{1,12}", agent_authored in any::<bool>()) {
        for kind in 0..OP_COUNT {
            let (name, mut project, op) = generated_op_case(kind, &salt, agent_authored);
            apply(&mut project, &op)
                .unwrap_or_else(|error| panic!("generated {name} failed: {error:?}"));
            prop_assert!(validate(&project).is_empty(), "{} left an invalid project", name);
        }
    }

    #[test]
    fn law_drawable(title in "[A-Za-z0-9 ]{1,20}", color in prop::sample::select(vec!["#000000", "#123456", "white", "red"])) {
        let mut project = fixture();
        apply(&mut project, &Op::UpdatePanel {
            shot: "shot-1".into(),
            take: "take-1".into(),
            panel: "panel-1".into(),
            patch: patch([("title", json!(title)), ("background", json!(color))]),
        }).expect("generated drawable edit");
        prop_assert!(validate(&project).is_empty());
        let root = tempfile::tempdir().expect("render root");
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
                    }
                }
            }
        }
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
        let mut probe = fixture();
        let left_footprints = apply(&mut probe, &first).expect("left edit").footprints;
        let mut probe = fixture();
        let right_footprints = apply(&mut probe, &second).expect("right edit").footprints;
        prop_assert!(disjoint(&left_footprints, &right_footprints));

        let mut left_then_right = fixture();
        apply(&mut left_then_right, &first).expect("first edit");
        apply(&mut left_then_right, &second).expect("second edit");
        let mut right_then_left = fixture();
        apply(&mut right_then_left, &second).expect("second edit");
        apply(&mut right_then_left, &first).expect("first edit");
        prop_assert_eq!(left_then_right, right_then_left);
    }

    #[test]
    fn law_determinism(title in "[A-Za-z0-9 ]{1,20}") {
        let mut project = fixture();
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
