use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use serde_json::{Map, json};
use storyboard_core::{
    Author, Cut, Occurrence, OccurrencePatch, Op, Pin, Project, Source, Sticky, StickyKind,
    TextField, Timing, apply, validate,
};

fn fixture() -> Project {
    serde_json::from_str(include_str!("fixtures/small.json")).expect("fixture parses")
}

#[derive(Clone, Debug)]
enum Step {
    Text(String),
    Reorder(u8),
    Move(u8, i16, u16, i16, u16),
    AddSticky,
    Resolve,
    Trim(u8, u8, u8),
    RemoveOccurrence,
    RemoveKeyframe,
    RemoveLayer,
    RemoveSticky,
    Batch(String),
    SetLayer(String),
    AddCut,
    AddScene,
    DuplicateTake,
    RemoveCut,
    RemoveScene,
    RemoveTake,
    Rejected,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        "[a-z]{0,24}".prop_map(Step::Text),
        (0u8..3).prop_map(Step::Reorder),
        (0u8..6, -500i16..500, 1u16..1000, -500i16..500, 1u16..1000).prop_map(
            |(node, x, x_fraction, y, y_fraction)| {
                Step::Move(node, x, x_fraction, y, y_fraction)
            }
        ),
        Just(Step::AddSticky),
        Just(Step::Resolve),
        (0u8..20, 21u8..48, 0u8..3).prop_map(|(start, end, kind)| Step::Trim(start, end, kind)),
        Just(Step::RemoveOccurrence),
        Just(Step::RemoveKeyframe),
        Just(Step::RemoveLayer),
        Just(Step::RemoveSticky),
        "[a-z]{0,24}".prop_map(Step::Batch),
        "[a-z]{0,24}".prop_map(Step::SetLayer),
        Just(Step::AddCut),
        Just(Step::AddScene),
        Just(Step::DuplicateTake),
        Just(Step::RemoveCut),
        Just(Step::RemoveScene),
        Just(Step::RemoveTake),
        Just(Step::Rejected),
    ]
}

fn collision_pair() -> impl Strategy<Value = (Step, Step)> {
    (0u8..3, -500i16..500, 1u16..1000, -500i16..500, 1u16..1000).prop_map(
        |(kind, x, x_fraction, y, y_fraction)| {
            let add = match kind {
                0 => Step::AddSticky,
                1 => Step::AddCut,
                _ => Step::AddScene,
            };
            (Step::Move(kind + 3, x, x_fraction, y, y_fraction), add)
        },
    )
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    (collision_pair(), prop::collection::vec(step(), 0..=28)).prop_map(
        |((move_step, add_step), tail)| {
            let mut steps = Vec::with_capacity(tail.len() + 2);
            steps.push(move_step);
            steps.push(add_step);
            steps.extend(tail);
            steps
        },
    )
}

fn op_for(step: Step, index: usize, project: &Project) -> Op {
    match step {
        Step::Text(value) => Op::SetTakeText {
            scene_id: "a".into(),
            take_id: "t1".into(),
            field: TextField::Voice,
            value,
        },
        Step::Reorder(permutation) => {
            let order = match permutation {
                0 => ["occ-1", "occ-2", "occ-3"],
                1 => ["occ-2", "occ-1", "occ-3"],
                _ => ["occ-3", "occ-2", "occ-1"],
            };
            Op::ReorderCut {
                cut_id: "final".into(),
                order: order.into_iter().map(str::to_owned).collect(),
            }
        }
        Step::Move(node, x, x_fraction, y, y_fraction) => Op::MoveNode {
            node_id: match node {
                0 => "a".into(),
                1 => "alt".into(),
                2 => "sticky-1".into(),
                3 => format!("sticky-prop-{}", index + 1),
                4 => format!("prop-cut-{}", index + 1),
                _ => format!("prop-scene-{}", index + 1),
            },
            position: storyboard_core::Position {
                x: f64::from(x) + f64::from(x_fraction) / 1001.0,
                y: f64::from(y) + f64::from(y_fraction) / 1001.0,
            },
        },
        Step::AddSticky => Op::AddSticky {
            sticky: Sticky {
                id: format!("sticky-prop-{index}"),
                text: "Question".into(),
                color: "#ffffff".into(),
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
                author: Author::Human,
                kind: StickyKind::Question,
                pinned_to: Pin::None,
                created: "2026-11-06T00:00:00Z".into(),
                resolved: false,
            },
            index: None,
        },
        Step::Resolve => Op::ResolveSticky {
            sticky_id: "sticky-1".into(),
            answer: Some(Sticky {
                id: format!("answer-prop-{index}"),
                text: "Answer".into(),
                color: "#ffffff".into(),
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
                author: Author::Human,
                kind: StickyKind::Answer,
                pinned_to: Pin::None,
                created: "2026-11-06T00:00:00Z".into(),
                resolved: false,
            }),
        },
        Step::Trim(start, end, kind) => Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch {
                in_frame: Some(start.into()),
                out_frame: match kind {
                    0 => None,
                    1 => Some(None),
                    _ => Some(Some(end.into())),
                },
                timing: Some(Timing::Ripple),
                ..OccurrencePatch::default()
            },
        },
        Step::RemoveOccurrence => Op::RemoveOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-2".into(),
        },
        Step::RemoveKeyframe => Op::RemoveKeyframe {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k2".into(),
        },
        Step::RemoveLayer => Op::RemoveLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "solid".into(),
        },
        Step::RemoveSticky => Op::RemoveSticky {
            sticky_id: "sticky-1".into(),
        },
        Step::Batch(value) => Op::Batch {
            ops: vec![
                Op::SetProjectTitle {
                    title: value.clone(),
                },
                Op::Batch {
                    ops: vec![Op::SetTakeText {
                        scene_id: "a".into(),
                        take_id: "t1".into(),
                        field: TextField::Action,
                        value,
                    }],
                },
            ],
        },
        Step::SetLayer(value) => Op::SetLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "text".into(),
            patch: Map::from_iter([(String::from("text"), json!(value))]),
        },
        Step::AddCut => Op::AddCut {
            cut: Cut {
                id: format!("prop-cut-{index}"),
                name: "Property cut".into(),
                items: vec![Occurrence {
                    id: format!("prop-occ-{index}"),
                    source: Source::Scene {
                        scene_id: "a".into(),
                        take_id: "t1".into(),
                    },
                    in_frame: 0,
                    out_frame: None,
                    timing: Timing::Ripple,
                    slot_frames: 48,
                }],
            },
            index: None,
        },
        Step::AddScene => {
            let mut scene = project.scenes[0].clone();
            scene.id = format!("prop-scene-{index}");
            scene.title = "Property scene".into();
            Op::AddScene {
                scene,
                position: None,
                index: None,
            }
        }
        Step::DuplicateTake => Op::DuplicateTake {
            scene_id: "a".into(),
            from_take: "t1".into(),
            take_id: format!("prop-take-{index}"),
            name: "Property take".into(),
        },
        Step::RemoveCut => Op::RemoveCut {
            cut_id: project
                .cuts
                .iter()
                .find(|cut| cut.id.starts_with("prop-cut-"))
                .map(|cut| cut.id.clone())
                .unwrap_or_else(|| "alt".into()),
        },
        Step::RemoveScene => Op::RemoveScene {
            scene_id: project
                .scenes
                .iter()
                .find(|scene| scene.id.starts_with("prop-scene-"))
                .map(|scene| scene.id.clone())
                .unwrap_or_else(|| "c".into()),
        },
        Step::RemoveTake => Op::RemoveTake {
            scene_id: "a".into(),
            take_id: project.scenes[0]
                .takes
                .iter()
                .find(|take| take.id.starts_with("prop-take-"))
                .map(|take| take.id.clone())
                .unwrap_or_else(|| "t2".into()),
        },
        Step::Rejected => Op::SetLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "text".into(),
            patch: Map::from_iter([(String::from("id"), json!("changed"))]),
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn accepted_operations_remain_valid(steps in steps()) {
        let mut project = fixture();
        for (index, step) in steps.into_iter().enumerate() {
            let operation = op_for(step, index, &project);
            let before = project.clone();
            match apply(&mut project, &operation) {
                Ok(_) => prop_assert!(validate(&project).is_ok()),
                Err(_) => prop_assert_eq!(&project, &before),
            }
        }
    }

    #[test]
    fn inverse_sequence_restores_original(steps in steps()) {
        let original = fixture();
        let mut project = original.clone();
        let mut inverses = Vec::new();
        for (index, step) in steps.into_iter().enumerate() {
            let operation = op_for(step, index, &project);
            let before = project.clone();
            match apply(&mut project, &operation) {
                Ok(inverse) => {
                    inverses.push(inverse);
                    prop_assert!(validate(&project).is_ok());
                }
                Err(_) => prop_assert_eq!(&project, &before),
            }
        }
        for inverse in inverses.into_iter().rev() {
            apply(&mut project, &inverse).expect("inverse applies");
        }
        prop_assert_eq!(project, original);
    }

    #[test]
    fn returned_inverses_survive_json(steps in steps()) {
        let mut project = fixture();
        for (index, step) in steps.into_iter().enumerate() {
            let operation = op_for(step, index, &project);
            let before = project.clone();
            match apply(&mut project, &operation) {
                Ok(inverse) => {
                    let encoded = serde_json::to_string(&inverse).expect("inverse serializes");
                    let decoded: Op = serde_json::from_str(&encoded).expect("inverse deserializes");
                    prop_assert_eq!(&decoded, &inverse);
                    let mut restored = project.clone();
                    apply(&mut restored, &decoded).expect("decoded inverse applies");
                    prop_assert_eq!(restored, before);
                }
                Err(_) => prop_assert_eq!(&project, &before),
            }
        }
    }
}

#[test]
fn property_strategy_reaches_every_removal() {
    const CASES: u32 = 256;
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases: CASES,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, &[5; 32]),
    );
    let strategy = steps();
    let mut accepted = std::collections::HashSet::new();
    let mut collisions = std::collections::HashSet::new();

    for _ in 0..CASES {
        let generated = strategy
            .new_tree(&mut runner)
            .expect("fixed-seed sequence generates")
            .current();
        let mut project = fixture();
        for (index, step) in generated.into_iter().enumerate() {
            let operation = op_for(step, index, &project);
            let collision = match &operation {
                Op::AddSticky { sticky, .. } => project
                    .layout
                    .positions
                    .contains_key(&sticky.id)
                    .then_some("add_sticky"),
                Op::AddCut { cut, .. } => project
                    .layout
                    .positions
                    .contains_key(&cut.id)
                    .then_some("add_cut"),
                Op::AddScene { scene, .. } => project
                    .layout
                    .positions
                    .contains_key(&scene.id)
                    .then_some("add_scene"),
                _ => None,
            };
            if apply(&mut project, &operation).is_ok() {
                if let Some(collision) = collision {
                    collisions.insert(collision);
                }
                match operation {
                    Op::RemoveCut { .. } => {
                        accepted.insert("remove_cut");
                    }
                    Op::RemoveScene { .. } => {
                        accepted.insert("remove_scene");
                    }
                    Op::RemoveTake { .. } => {
                        accepted.insert("remove_take");
                    }
                    _ => {}
                }
            }
        }
    }

    assert_eq!(
        accepted,
        ["remove_cut", "remove_scene", "remove_take"].into()
    );
    assert_eq!(collisions, ["add_sticky", "add_cut", "add_scene"].into());
}
