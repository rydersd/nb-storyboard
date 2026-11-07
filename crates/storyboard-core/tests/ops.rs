use serde_json::{Map, Value, json};
use storyboard_core::{
    Author, Cut, Footprint, Occurrence, OccurrencePatch, Op, OpError, Pin, Project, Source, Sticky,
    StickyKind, TextField, Timing, apply, compile_cut, footprints, overlaps,
};

fn fixture() -> Project {
    serde_json::from_str(include_str!("fixtures/small.json")).expect("fixture parses")
}

fn occurrence(id: &str, scene_id: &str, take_id: &str) -> Occurrence {
    Occurrence {
        id: id.into(),
        source: Source::Scene {
            scene_id: scene_id.into(),
            take_id: take_id.into(),
        },
        in_frame: 0,
        out_frame: None,
        timing: Timing::Ripple,
        slot_frames: 48,
    }
}

fn sticky(id: &str, pin: Pin, kind: StickyKind) -> Sticky {
    Sticky {
        id: id.into(),
        text: "Question".into(),
        color: "#ffffff".into(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
        author: Author::Human,
        kind,
        pinned_to: pin,
        created: "2026-11-06T00:00:00Z".into(),
        resolved: false,
    }
}

fn apply_inverse(project: &mut Project, inverse: Op, original: &Project) {
    apply(project, &inverse).expect("inverse applies");
    assert_eq!(project, original);
}

#[test]
fn set_take_text_and_inverse() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetTakeText {
            scene_id: "a".into(),
            take_id: "t1".into(),
            field: TextField::Voice,
            value: "Narration".into(),
        },
    )
    .expect("text applies");
    assert_eq!(project.scenes[0].takes[0].body.text.voice, "Narration");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn reorder_cut_changes_compile_order() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::ReorderCut {
            cut_id: "final".into(),
            order: vec!["occ-2".into(), "occ-1".into(), "occ-3".into()],
        },
    )
    .expect("reorder applies");
    let compiled = compile_cut(&project, "final").expect("cut compiles");
    assert_eq!(compiled.segments[0].scene_id, "b");
    assert_eq!(compiled.segments[0].take_id, "t1");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn reorder_rejects_bad_order() {
    for order in [vec!["occ-1", "occ-1", "occ-3"], vec!["occ-1", "occ-2"]] {
        let mut project = fixture();
        let original = project.clone();
        assert!(matches!(
            apply(
                &mut project,
                &Op::ReorderCut {
                    cut_id: "final".into(),
                    order: order.into_iter().map(str::to_owned).collect(),
                },
            ),
            Err(OpError::Invalid(_))
        ));
        assert_eq!(project, original);
    }
}

#[test]
fn insert_remove_occurrence_inverse() {
    let mut project = fixture();
    let original = project.clone();
    let remove_inverse = apply(
        &mut project,
        &Op::RemoveOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-2".into(),
        },
    )
    .expect("remove applies");
    assert!(matches!(&remove_inverse, Op::InsertOccurrence { .. }));
    apply(&mut project, &remove_inverse).expect("insert inverse applies");
    let compiled = compile_cut(&project, "final").expect("cut compiles");
    assert_eq!(
        compiled
            .segments
            .iter()
            .map(|segment| segment.scene_id.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b", "c", "a"]
    );
    assert_eq!(project, original);
}

#[test]
fn remove_scene_in_use_rejected() {
    let mut project = fixture();
    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &Op::RemoveScene {
                scene_id: "a".into(),
            },
        ),
        Err(OpError::InUse { by, .. }) if by == ["final", "alt"]
    ));
    assert_eq!(project, original);
}

#[test]
fn remove_scene_free_removes_layout() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::RemoveOccurrence {
            cut_id: "alt".into(),
            occurrence_id: "occ-alt-1".into(),
        },
    )
    .expect("remove source occurrence");
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveScene {
            scene_id: "c".into(),
        },
    )
    .expect("free scene removes");
    assert!(!project.layout.positions.contains_key("c"));
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn duplicate_take_copies_body() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::DuplicateTake {
            scene_id: "a".into(),
            from_take: "t1".into(),
            take_id: "t3".into(),
            name: "Third take".into(),
        },
    )
    .expect("duplicate applies");
    let takes = &project.scenes[0].takes;
    assert_eq!(takes[2].body, takes[0].body);
    assert_ne!(takes[2].id, takes[0].id);
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn set_layer_patch_merges() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "text".into(),
            patch: Map::from_iter([(String::from("text"), json!("New"))]),
        },
    )
    .expect("layer patch applies");
    assert_eq!(
        serde_json::to_value(&project.scenes[0].takes[0].body.keyframes[0].layers[1])
            .expect("layer serializes")["text"],
        "New"
    );
    apply_inverse(&mut project, inverse, &original);

    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &Op::SetLayer {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                layer_id: "text".into(),
                patch: Map::from_iter([(String::from("id"), json!("x"))]),
            },
        ),
        Err(OpError::Invalid(_))
    ));
    assert_eq!(project, original);
}

#[test]
fn remove_keyframe_unpins_stickies() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveKeyframe {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
        },
    )
    .expect("keyframe removes");
    assert_eq!(project.stickies[1].pinned_to, Pin::None);
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn sticky_pins_resolve() {
    let mut project = fixture();
    let original = project.clone();
    let pinned = sticky(
        "sticky-occ",
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-1".into(),
        },
        StickyKind::Question,
    );
    let add_inverse = apply(
        &mut project,
        &Op::AddSticky {
            sticky: pinned,
            index: None,
        },
    )
    .expect("sticky adds");
    let answer = sticky("sticky-answer", Pin::None, StickyKind::Answer);
    let resolve_inverse = apply(
        &mut project,
        &Op::ResolveSticky {
            sticky_id: "sticky-occ".into(),
            answer: Some(answer),
        },
    )
    .expect("sticky resolves");
    assert!(
        project
            .stickies
            .iter()
            .any(|sticky| sticky.id == "sticky-answer")
    );
    assert!(
        project
            .stickies
            .iter()
            .find(|sticky| sticky.id == "sticky-occ")
            .expect("sticky remains")
            .resolved
    );
    apply(&mut project, &resolve_inverse).expect("resolve inverse applies");
    apply(&mut project, &add_inverse).expect("add inverse applies");
    assert_eq!(project, original);
}

#[test]
fn add_cut_with_cycle_rejected() {
    let mut project = fixture();
    let original = project.clone();
    let root_inverse = apply(
        &mut project,
        &Op::AddCut {
            cut: Cut {
                id: "nested-root".into(),
                name: "Nested root".into(),
                items: vec![Occurrence {
                    id: "occ-nested-root".into(),
                    source: Source::Cut {
                        cut_id: "final".into(),
                    },
                    in_frame: 0,
                    out_frame: None,
                    timing: Timing::Ripple,
                    slot_frames: 48,
                }],
            },
            index: None,
        },
    )
    .expect("root nesting is not itself a cycle");
    apply_inverse(&mut project, root_inverse, &original);
    assert!(matches!(
        apply(
            &mut project,
            &Op::AddCut {
                cut: Cut {
                    id: "cycle".into(),
                    name: "Cycle".into(),
                    items: vec![Occurrence {
                        id: "occ-cycle".into(),
                        source: Source::Cut {
                            cut_id: "cycle".into(),
                        },
                        in_frame: 0,
                        out_frame: None,
                        timing: Timing::Ripple,
                        slot_frames: 48,
                    }],
                },
                index: None,
            },
        ),
        Err(OpError::Validation(_))
    ));
    assert_eq!(project, original);
}

#[test]
fn batch_is_atomic() {
    let mut project = fixture();
    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &Op::Batch {
                ops: vec![
                    Op::SetProjectTitle {
                        title: "Changed".into(),
                    },
                    Op::RemoveScene {
                        scene_id: "a".into(),
                    },
                ],
            },
        ),
        Err(OpError::InUse { .. })
    ));
    assert_eq!(project, original);
}

#[test]
fn footprints_overlap_rules() {
    assert!(!overlaps(
        &[Footprint("cut/final/order".into())],
        &[Footprint("occ/final/occ-1".into())]
    ));
    assert!(overlaps(
        &[Footprint("kf/a/t1/k1".into())],
        &[Footprint("kf/a/t1/k1/layer/x".into())]
    ));
    assert!(!overlaps(
        &[Footprint("take/a/t1/text/voice".into())],
        &[Footprint("take/a/t1/text/action".into())]
    ));
    assert_eq!(
        footprints(&Op::SetProjectTitle {
            title: "Changed".into(),
        }),
        vec![Footprint("project/title".into())]
    );
}

#[test]
fn remove_occurrence_unpins_stickies() {
    let mut project = fixture();
    let pin = Pin::Occurrence {
        cut: "final".into(),
        id: "occ-2".into(),
    };
    apply(
        &mut project,
        &Op::AddSticky {
            sticky: sticky("sticky-occ", pin.clone(), StickyKind::Question),
            index: None,
        },
    )
    .expect("pinned sticky adds");
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-2".into(),
        },
    )
    .expect("occurrence removes");
    assert_eq!(
        project
            .stickies
            .iter()
            .find(|sticky| sticky.id == "sticky-occ")
            .expect("sticky remains")
            .pinned_to,
        Pin::None
    );
    apply_inverse(&mut project, inverse, &original);
    assert_eq!(
        project
            .stickies
            .iter()
            .find(|sticky| sticky.id == "sticky-occ")
            .expect("sticky returns")
            .pinned_to,
        pin
    );
}

#[test]
fn remove_take_unpins_stickies() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::RemoveOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
        },
    )
    .expect("source occurrence removes");
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveTake {
            scene_id: "a".into(),
            take_id: "t1".into(),
        },
    )
    .expect("take removes");
    assert_eq!(project.stickies[1].pinned_to, Pin::None);
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn remove_scene_unpins_stickies() {
    let mut project = fixture();
    for (cut_id, occurrence_id) in [("final", "occ-1"), ("alt", "occ-alt-2")] {
        apply(
            &mut project,
            &Op::RemoveOccurrence {
                cut_id: cut_id.into(),
                occurrence_id: occurrence_id.into(),
            },
        )
        .expect("source occurrence removes");
    }
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveScene {
            scene_id: "a".into(),
        },
    )
    .expect("scene removes");
    assert_eq!(project.stickies[0].pinned_to, Pin::None);
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn set_occurrence_swaps_take() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch {
                take_id: Some("t2".into()),
                ..OccurrencePatch::default()
            },
        },
    )
    .expect("take swap applies");
    assert_eq!(
        compile_cut(&project, "final")
            .expect("cut compiles")
            .segments[0]
            .take_id,
        "t2"
    );
    apply_inverse(&mut project, inverse, &original);

    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &Op::SetOccurrence {
                cut_id: "final".into(),
                occurrence_id: "occ-1".into(),
                patch: OccurrencePatch {
                    take_id: Some("missing".into()),
                    ..OccurrencePatch::default()
                },
            },
        ),
        Err(OpError::NotFound(_))
    ));
    assert_eq!(project, original);
    assert!(matches!(
        apply(
            &mut project,
            &Op::SetOccurrence {
                cut_id: "final".into(),
                occurrence_id: "occ-3".into(),
                patch: OccurrencePatch {
                    take_id: Some("t2".into()),
                    ..OccurrencePatch::default()
                },
            },
        ),
        Err(OpError::Invalid(_))
    ));
}

#[test]
fn set_occurrence_swap_to_shorter_take_rejected() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::SetTakeDuration {
            scene_id: "a".into(),
            take_id: "t2".into(),
            duration: 1.0,
        },
    )
    .expect("shorten t2");
    apply(
        &mut project,
        &Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch {
                in_frame: Some(30),
                out_frame: Some(Some(40)),
                ..OccurrencePatch::default()
            },
        },
    )
    .expect("trim remains valid on t1");
    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &Op::SetOccurrence {
                cut_id: "final".into(),
                occurrence_id: "occ-1".into(),
                patch: OccurrencePatch {
                    take_id: Some("t2".into()),
                    ..OccurrencePatch::default()
                },
            },
        ),
        Err(OpError::Validation(_))
    ));
    assert_eq!(project, original);
}

#[test]
fn add_cut_from_path_compiles() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::AddCut {
            cut: Cut {
                id: "path".into(),
                name: "Path".into(),
                items: vec![
                    occurrence("path-1", "b", "t1"),
                    occurrence("path-2", "a", "t2"),
                ],
            },
            index: None,
        },
    )
    .expect("path cut adds");
    let compiled = compile_cut(&project, "path").expect("path compiles");
    assert_eq!(
        compiled
            .segments
            .iter()
            .map(|segment| format!("{}/{}", segment.scene_id, segment.take_id))
            .collect::<Vec<_>>(),
        vec!["b/t1", "a/t2"]
    );
    assert_eq!(project.root_cut, "final");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn set_occurrence_trims() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch {
                in_frame: Some(10),
                out_frame: Some(Some(30)),
                ..OccurrencePatch::default()
            },
        },
    )
    .expect("trim applies");
    assert_eq!(
        compile_cut(&project, "final")
            .expect("cut compiles")
            .segments[0]
            .end_frame,
        20
    );
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn sticky_repin_and_inverse() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetSticky {
            sticky_id: "sticky-1".into(),
            patch: Map::from_iter([(
                String::from("pinned_to"),
                json!({ "to": "occurrence", "cut": "final", "id": "occ-2" }),
            )]),
        },
    )
    .expect("sticky repins");
    assert_eq!(
        project.stickies[0].pinned_to,
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-2".into(),
        }
    );
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn occurrence_patch_clear_out_frame_survives_json() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch {
                out_frame: Some(Some(24)),
                ..OccurrencePatch::default()
            },
        },
    )
    .expect("out frame sets");
    let original = project.clone();
    let operation: Op = serde_json::from_str(
        r#"{"op":"set_occurrence","cut_id":"final","occurrence_id":"occ-1","patch":{"out_frame":null}}"#,
    )
    .expect("operation parses");
    let Op::SetOccurrence { patch, .. } = operation else {
        panic!("expected occurrence patch");
    };
    assert_eq!(patch.out_frame, Some(None));
    let inverse = apply(
        &mut project,
        &Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch,
        },
    )
    .expect("out frame clears");
    assert_eq!(project.cuts[0].items[0].out_frame, None);
    let encoded = serde_json::to_string(&inverse).expect("inverse serializes");
    let decoded: Op = serde_json::from_str(&encoded).expect("inverse deserializes");
    apply_inverse(&mut project, decoded, &original);
}

#[test]
fn remove_cut_inverse_applies_after_root_change() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::SetRootCut {
            cut_id: "alt".into(),
        },
    )
    .expect("root changes");
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveCut {
            cut_id: "final".into(),
        },
    )
    .expect("former root removes");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn set_layer_inverse_restores_null_extra() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "text".into(),
            patch: Map::from_iter([(String::from("extra_note"), json!(null))]),
        },
    )
    .expect("null extra applies");
    assert_eq!(
        serde_json::to_value(&project.scenes[0].takes[0].body.keyframes[0].layers[1])
            .expect("layer serializes")["extra_note"],
        Value::Null
    );
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn set_layer_type_change_inverse_is_exact() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::SetLayer {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
            layer_id: "text".into(),
            patch: Map::from_iter([
                (String::from("type"), json!("solid")),
                (String::from("fill"), json!("#123456")),
            ]),
        },
    )
    .expect("type change applies");
    apply_inverse(&mut project, inverse, &original);
}

fn nested_batch(depth: usize, leaf: Op) -> Op {
    (0..depth).fold(leaf, |operation, _| Op::Batch {
        ops: vec![operation],
    })
}

fn batch_depth(operation: &Op) -> usize {
    match operation {
        Op::Batch { ops } => 1 + ops.iter().map(batch_depth).max().unwrap_or_default(),
        _ => 0,
    }
}

#[test]
fn deep_batch_inverse_applies() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &nested_batch(
            8,
            Op::SetProjectTitle {
                title: "Nested".into(),
            },
        ),
    )
    .expect("depth-eight batch applies");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn repeated_inverse_does_not_grow_depth() {
    let mut project = fixture();
    let mut inverse = apply(
        &mut project,
        &Op::Batch {
            ops: vec![
                Op::SetProjectTitle {
                    title: "First".into(),
                },
                Op::Batch {
                    ops: vec![Op::SetSceneTitle {
                        scene_id: "a".into(),
                        title: "Changed".into(),
                    }],
                },
            ],
        },
    )
    .expect("initial batch applies");
    for _ in 0..40 {
        assert!(
            batch_depth(&inverse) <= 1,
            "inverse is flattened: {inverse:?}"
        );
        inverse = apply(&mut project, &inverse).expect("inverse hop applies");
    }
}

#[test]
fn batch_depth_nine_is_invalid() {
    let mut project = fixture();
    let original = project.clone();
    assert!(matches!(
        apply(
            &mut project,
            &nested_batch(
                9,
                Op::SetProjectTitle {
                    title: "Too deep".into(),
                },
            ),
        ),
        Err(OpError::Invalid(_))
    ));
    assert_eq!(project, original);
}

#[test]
fn op_pair_footprints_overlap() {
    let layer = fixture().scenes[0].takes[0].body.keyframes[0].layers[0].clone();
    let pairs = [
        (
            Op::RemoveTake {
                scene_id: "a".into(),
                take_id: "t1".into(),
            },
            Op::SetTakeText {
                scene_id: "a".into(),
                take_id: "t1".into(),
                field: TextField::Voice,
                value: "x".into(),
            },
        ),
        (
            Op::RemoveCut {
                cut_id: "final".into(),
            },
            Op::ReorderCut {
                cut_id: "final".into(),
                order: vec![],
            },
        ),
        (
            Op::RemoveKeyframe {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
            },
            Op::SetLayer {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                layer_id: "text".into(),
                patch: Map::new(),
            },
        ),
        (
            Op::RemoveScene {
                scene_id: "a".into(),
            },
            Op::SetTakeText {
                scene_id: "a".into(),
                take_id: "t1".into(),
                field: TextField::Voice,
                value: "x".into(),
            },
        ),
        (
            Op::RemoveScene {
                scene_id: "a".into(),
            },
            Op::MoveNode {
                node_id: "a".into(),
                position: storyboard_core::Position { x: 1.0, y: 1.0 },
            },
        ),
        (
            Op::AddLayer {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                index: 0,
                layer: layer.clone(),
            },
            Op::ReorderLayers {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                order: vec![],
            },
        ),
        (
            Op::RemoveLayer {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                layer_id: "solid".into(),
            },
            Op::ReorderLayers {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                order: vec![],
            },
        ),
        (
            Op::RemoveOccurrence {
                cut_id: "final".into(),
                occurrence_id: "occ-1".into(),
            },
            Op::ReorderCut {
                cut_id: "final".into(),
                order: vec![],
            },
        ),
        (
            Op::SetRootCut {
                cut_id: "final".into(),
            },
            Op::RemoveCut {
                cut_id: "final".into(),
            },
        ),
        (
            Op::DuplicateTake {
                scene_id: "a".into(),
                from_take: "t1".into(),
                take_id: "t3".into(),
                name: "Take 3".into(),
            },
            Op::SetKeyframeField {
                scene_id: "a".into(),
                take_id: "t1".into(),
                keyframe_id: "k1".into(),
                field: storyboard_core::KeyframeField::Title,
                value: json!("Changed"),
            },
        ),
    ];
    for (left, right) in pairs {
        assert!(
            overlaps(&footprints(&left), &footprints(&right)),
            "{left:?} should overlap {right:?}"
        );
    }
    assert!(!overlaps(
        &footprints(&Op::SetTakeText {
            scene_id: "a".into(),
            take_id: "t1".into(),
            field: TextField::Voice,
            value: "x".into()
        }),
        &footprints(&Op::SetTakeText {
            scene_id: "a".into(),
            take_id: "t1".into(),
            field: TextField::Action,
            value: "x".into()
        }),
    ));
    assert!(!overlaps(
        &footprints(&Op::ReorderCut {
            cut_id: "final".into(),
            order: vec![]
        }),
        &footprints(&Op::SetOccurrence {
            cut_id: "final".into(),
            occurrence_id: "occ-1".into(),
            patch: OccurrencePatch::default()
        }),
    ));
}

#[test]
fn remove_cut_unpins_stickies_and_restores_layout() {
    let mut project = fixture();
    apply(
        &mut project,
        &Op::AddSticky {
            sticky: sticky(
                "sticky-final",
                Pin::Occurrence {
                    cut: "final".into(),
                    id: "occ-1".into(),
                },
                StickyKind::Question,
            ),
            index: None,
        },
    )
    .expect("pinned sticky adds");
    apply(
        &mut project,
        &Op::SetRootCut {
            cut_id: "alt".into(),
        },
    )
    .expect("root changes");
    apply(
        &mut project,
        &Op::MoveNode {
            node_id: "final".into(),
            position: storyboard_core::Position { x: 800.0, y: 0.0 },
        },
    )
    .expect("cut is positioned");
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveCut {
            cut_id: "final".into(),
        },
    )
    .expect("cut removes");
    assert!(!project.layout.positions.contains_key("final"));
    assert_eq!(
        project
            .stickies
            .iter()
            .find(|sticky| sticky.id == "sticky-final")
            .expect("sticky remains")
            .pinned_to,
        Pin::None
    );
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn remove_sticky_inverse_restores_layout() {
    let mut project = fixture();
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::RemoveSticky {
            sticky_id: "sticky-1".into(),
        },
    )
    .expect("sticky removes");
    assert!(!project.layout.positions.contains_key("sticky-1"));
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn move_node_places_existing_entities_and_clears_first_placement() {
    let mut project = fixture();
    let original = project.clone();
    for node_id in ["a", "final", "sticky-1"] {
        let inverse = apply(
            &mut project,
            &Op::MoveNode {
                node_id: node_id.into(),
                position: storyboard_core::Position { x: 7.0, y: 9.0 },
            },
        )
        .expect("existing entity places");
        if node_id == "final" {
            assert!(matches!(inverse, Op::ClearNode { .. }));
        }
    }
    assert!(matches!(
        apply(
            &mut project,
            &Op::MoveNode {
                node_id: "invalid/id".into(),
                position: storyboard_core::Position { x: 0.0, y: 0.0 }
            }
        ),
        Err(OpError::Invalid(_))
    ));
    assert!(project.layout.positions.contains_key("final"));
    assert_ne!(project, original);
}

#[test]
fn clear_node_inverse_on_orphan_key_applies() {
    let mut project = fixture();
    project.layout.positions.insert(
        "orphan".into(),
        storyboard_core::Position { x: 1.5, y: 2.5 },
    );
    let original = project.clone();
    let inverse = apply(
        &mut project,
        &Op::ClearNode {
            node_id: "orphan".into(),
        },
    )
    .expect("orphan layout key clears");
    assert!(!project.layout.positions.contains_key("orphan"));
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn add_over_orphan_position_undoes_exactly() {
    let old_position = storyboard_core::Position { x: -3.0, y: 11.0 };
    let new_position = storyboard_core::Position { x: 23.0, y: 41.0 };

    let mut scene_project = fixture();
    scene_project
        .layout
        .positions
        .insert("orphan-scene".into(), old_position.clone());
    let scene_original = scene_project.clone();
    let mut scene = scene_project.scenes[0].clone();
    scene.id = "orphan-scene".into();
    let scene_inverse = apply(
        &mut scene_project,
        &Op::AddScene {
            scene,
            position: Some(new_position.clone()),
            index: None,
        },
    )
    .expect("scene adds over orphan layout");
    assert!(matches!(
        scene_inverse,
        Op::Batch { ref ops }
            if matches!(ops.as_slice(), [Op::RemoveScene { .. }, Op::MoveNode { .. }])
    ));
    apply_inverse(&mut scene_project, scene_inverse, &scene_original);

    let mut cut_project = fixture();
    cut_project
        .layout
        .positions
        .insert("orphan-cut".into(), old_position.clone());
    let cut_original = cut_project.clone();
    let cut_inverse = apply(
        &mut cut_project,
        &Op::AddCut {
            cut: Cut {
                id: "orphan-cut".into(),
                name: "Orphan cut".into(),
                items: vec![occurrence("orphan-occurrence", "a", "t1")],
            },
            index: None,
        },
    )
    .expect("cut adds over orphan layout");
    assert!(matches!(
        cut_inverse,
        Op::Batch { ref ops }
            if matches!(ops.as_slice(), [Op::RemoveCut { .. }, Op::MoveNode { .. }])
    ));
    apply_inverse(&mut cut_project, cut_inverse, &cut_original);

    let mut sticky_project = fixture();
    sticky_project
        .layout
        .positions
        .insert("orphan-sticky".into(), old_position.clone());
    let sticky_original = sticky_project.clone();
    let sticky_inverse = apply(
        &mut sticky_project,
        &Op::AddSticky {
            sticky: sticky("orphan-sticky", Pin::None, StickyKind::Question),
            index: None,
        },
    )
    .expect("sticky adds over orphan layout");
    assert!(matches!(
        sticky_inverse,
        Op::Batch { ref ops }
            if matches!(ops.as_slice(), [Op::RemoveSticky { .. }, Op::MoveNode { .. }])
    ));
    apply_inverse(&mut sticky_project, sticky_inverse, &sticky_original);

    let mut answer_project = fixture();
    let answer_original = answer_project.clone();
    let move_inverse = apply(
        &mut answer_project,
        &Op::MoveNode {
            node_id: "orphan-answer".into(),
            position: old_position,
        },
    )
    .expect("orphan answer position moves");
    let resolve_inverse = apply(
        &mut answer_project,
        &Op::ResolveSticky {
            sticky_id: "sticky-1".into(),
            answer: Some(sticky("orphan-answer", Pin::None, StickyKind::Answer)),
        },
    )
    .expect("answer resolves over orphan layout");
    assert!(matches!(
        resolve_inverse,
        Op::Batch { ref ops }
            if matches!(
                ops.as_slice(),
                [Op::RemoveSticky { .. }, Op::MoveNode { .. }, Op::SetSticky { .. }]
            )
    ));
    apply(&mut answer_project, &resolve_inverse).expect("resolve inverse applies");
    apply_inverse(&mut answer_project, move_inverse, &answer_original);
}

#[test]
fn occurrence_patch_omitting_out_frame_survives_json() {
    let mut project = fixture();
    project.cuts[0].items[0].out_frame = Some(24);
    let original = project.clone();
    let forward = Op::SetOccurrence {
        cut_id: "final".into(),
        occurrence_id: "occ-1".into(),
        patch: OccurrencePatch {
            in_frame: Some(5),
            ..OccurrencePatch::default()
        },
    };
    let forward: Op =
        serde_json::from_str(&serde_json::to_string(&forward).expect("forward serializes"))
            .expect("forward deserializes");

    let inverse = apply(&mut project, &forward).expect("forward applies");
    assert_eq!(project.cuts[0].items[0].out_frame, Some(24));
    let inverse: Op =
        serde_json::from_str(&serde_json::to_string(&inverse).expect("inverse serializes"))
            .expect("inverse deserializes");
    apply_inverse(&mut project, inverse, &original);
}

#[test]
fn add_cut_and_insert_occurrence_unknown_sources_are_not_found() {
    let mut project = fixture();
    let original = project.clone();
    for operation in [
        Op::AddCut {
            cut: Cut {
                id: "unknown-source".into(),
                name: "Unknown".into(),
                items: vec![occurrence("unknown-occ", "missing", "take")],
            },
            index: None,
        },
        Op::InsertOccurrence {
            cut_id: "final".into(),
            index: 0,
            occurrence: occurrence("unknown-insert", "missing", "take"),
        },
    ] {
        assert!(matches!(
            apply(&mut project, &operation),
            Err(OpError::NotFound(_))
        ));
        assert_eq!(project, original);
    }
}

#[test]
fn duplicate_and_add_take_footprints_include_keyframes() {
    let take = fixture().scenes[0].takes[0].clone();
    let duplicate = footprints(&Op::DuplicateTake {
        scene_id: "a".into(),
        from_take: "t1".into(),
        take_id: "t3".into(),
        name: "Three".into(),
    });
    assert!(duplicate.contains(&Footprint("take/a/t1".into())));
    assert!(duplicate.contains(&Footprint("take/a/t3".into())));
    assert!(duplicate.contains(&Footprint("kf/a/t3".into())));
    let add = footprints(&Op::AddTake {
        scene_id: "a".into(),
        index: 0,
        take,
    });
    assert!(add.contains(&Footprint("kf/a/t1".into())));
}
