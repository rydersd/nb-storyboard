use std::time::{Duration, Instant};

use storyboard_core::{
    CompileError, Cut, MAX_CUT_DEPTH, Occurrence, Project, Source, Timing, compile_cut, sample,
    validate,
};

fn fixture() -> Project {
    serde_json::from_str(include_str!("fixtures/small.json")).unwrap()
}

#[test]
fn ripple_concatenates() {
    let compiled = compile_cut(&fixture(), "final").unwrap();

    assert_eq!(compiled.segments.len(), 4);
    assert_eq!(compiled.total_frames, 192);
    assert_eq!(compiled.segments[0].scene_id, "a");
    assert_eq!(compiled.segments[0].take_id, "t1");
    assert_eq!(compiled.segments[0].start_frame, 0);
    assert_eq!(compiled.segments[0].end_frame, 48);
    assert_eq!(
        compiled.segments[2].occurrence_path,
        vec!["occ-3", "occ-alt-1"]
    );
}

#[test]
fn locked_slot_shorter_trims_and_warns() {
    let mut project = fixture();
    project.cuts[0].items[0].timing = Timing::Locked;
    project.cuts[0].items[0].slot_frames = 20;

    let compiled = compile_cut(&project, "final").unwrap();
    assert_eq!(compiled.segments[0].end_frame, 20);
    assert!(
        compiled
            .warnings
            .contains(&"occ-1: 28 source frames are trimmed by the locked slot.".into())
    );
}

#[test]
fn locked_slot_longer_fills_and_warns() {
    let mut project = fixture();
    project.cuts[0].items[0].timing = Timing::Locked;
    project.cuts[0].items[0].slot_frames = 60;

    let compiled = compile_cut(&project, "final").unwrap();
    assert_eq!(compiled.segments[1].start_frame, 60);
    assert!(
        compiled
            .warnings
            .contains(&"occ-1: 12 frames of black/silence fill the locked slot.".into())
    );
}

#[test]
fn item_spans_include_locked_fill_and_nested_occurrence() {
    let mut project = fixture();
    project.cuts[1].items[0].timing = Timing::Locked;
    project.cuts[1].items[0].slot_frames = 100;
    project.cuts[0].items[2].in_frame = 60;

    assert!(validate(&project).is_ok());

    let alt = compile_cut(&project, "alt").unwrap();
    assert_eq!(alt.items.len(), 2);
    assert_eq!(alt.items[0].occurrence_id, "occ-alt-1");
    assert_eq!(alt.items[0].start, 0);
    assert_eq!(alt.items[0].frames, 100);
    assert_eq!(alt.items[1].occurrence_id, "occ-alt-2");
    assert_eq!(alt.items[1].start, 100);
    assert_eq!(alt.items[1].frames, 48);

    let final_cut = compile_cut(&project, "final").unwrap();
    assert_eq!(final_cut.items.len(), 3);
    assert_eq!(final_cut.items[2].occurrence_id, "occ-3");
    assert_eq!(final_cut.items[2].start, 96);
    assert_eq!(final_cut.items[2].frames, 88);
}

#[test]
fn trim_in_out() {
    let mut project = fixture();
    project.cuts[0].items[0].in_frame = 10;
    project.cuts[0].items[0].out_frame = Some(30);

    let compiled = compile_cut(&project, "final").unwrap();
    assert_eq!(compiled.segments[0].start_frame, 0);
    assert_eq!(compiled.segments[0].end_frame, 20);
    assert_eq!(compiled.segments[0].source_in_frame, 10);
}

#[test]
fn trim_exceeding_source_fails() {
    let mut project = fixture();
    project.cuts[0].items[0].out_frame = Some(49);

    assert!(matches!(
        compile_cut(&project, "final"),
        Err(CompileError::TrimExceedsSource(id)) if id == "occ-1"
    ));
}

#[test]
fn nested_cut_expands() {
    let compiled = compile_cut(&fixture(), "final").unwrap();
    assert_eq!(compiled.segments[2].scene_id, "c");
    assert_eq!(compiled.segments[2].take_id, "t1");
    assert_eq!(
        compiled.segments[2].occurrence_path,
        vec!["occ-3", "occ-alt-1"]
    );
}

#[test]
fn sample_inside_nested() {
    let sampled = sample(&fixture(), 100).unwrap().unwrap();
    assert_eq!(sampled.scene_id, "c");
    assert_eq!(sampled.take_id, "t1");
    assert_eq!(sampled.local_time, (100 - 96) as f64 / 24.0);
    assert_eq!(sampled.occurrence_path, vec!["occ-3", "occ-alt-1"]);
}

#[test]
fn sample_past_end_is_none() {
    assert!(sample(&fixture(), 192).unwrap().is_none());
}

#[test]
fn cycle_is_error() {
    let mut project = fixture();
    project.cuts[1].items.push(Occurrence {
        id: "occ-alt-3".into(),
        source: Source::Cut {
            cut_id: "final".into(),
        },
        in_frame: 0,
        out_frame: None,
        timing: Timing::Ripple,
        slot_frames: 1,
    });

    assert!(matches!(
        compile_cut(&project, "final"),
        Err(CompileError::Cycle)
    ));
}

#[test]
fn wide_nested_cut_fails_fast() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "wide-0".into();
    for depth in 0..20 {
        let items = if depth == 19 {
            vec![Occurrence {
                id: "wide-terminal".into(),
                source: Source::Scene {
                    scene_id: "a".into(),
                    take_id: "t1".into(),
                },
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 48,
            }]
        } else {
            (0..10)
                .map(|fanout| Occurrence {
                    id: format!("wide-{depth}-{fanout}"),
                    source: Source::Cut {
                        cut_id: format!("wide-{}", depth + 1),
                    },
                    in_frame: 0,
                    out_frame: None,
                    timing: Timing::Ripple,
                    slot_frames: 48,
                })
                .collect()
        };
        project.cuts.push(Cut {
            id: format!("wide-{depth}"),
            name: "Wide".into(),
            items,
        });
    }

    let started = Instant::now();
    assert!(matches!(
        compile_cut(&project, "wide-0"),
        Err(CompileError::TooManySegments)
    ));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "compile took {:?}",
        started.elapsed()
    );
}

#[test]
fn wide_trimmed_nested_cut_bounded_warnings() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "wide-0".into();
    for depth in 0..MAX_CUT_DEPTH {
        let items = if depth + 1 == MAX_CUT_DEPTH {
            (0..10)
                .map(|fanout| Occurrence {
                    id: format!("wide-{depth}-{fanout}"),
                    source: Source::Scene {
                        scene_id: "a".into(),
                        take_id: "t1".into(),
                    },
                    in_frame: 0,
                    out_frame: Some(1),
                    timing: Timing::Locked,
                    slot_frames: 2,
                })
                .collect()
        } else {
            (0..10)
                .map(|fanout| Occurrence {
                    id: format!("wide-{depth}-{fanout}"),
                    source: Source::Cut {
                        cut_id: format!("wide-{}", depth + 1),
                    },
                    in_frame: 0,
                    out_frame: Some(1),
                    timing: Timing::Ripple,
                    slot_frames: 1,
                })
                .collect()
        };
        project.cuts.push(Cut {
            id: format!("wide-{depth}"),
            name: "Wide".into(),
            items,
        });
    }

    let started = Instant::now();
    let compiled = compile_cut(&project, "wide-0").unwrap();
    assert_eq!(compiled.segments.len(), 10);
    assert_eq!(compiled.warnings.len(), 1_001);
    assert_eq!(
        compiled.warnings.last(),
        Some(&"18446744073709551615 more warnings omitted".into())
    );
    assert!(validate(&project).is_ok());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "compile and validation took {:?}",
        started.elapsed()
    );
}

#[test]
fn depth_overflow_is_cycle() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "depth-0".into();
    for depth in 0..=MAX_CUT_DEPTH {
        project.cuts.push(Cut {
            id: format!("depth-{depth}"),
            name: "Depth".into(),
            items: vec![Occurrence {
                id: format!("depth-occ-{depth}"),
                source: if depth == MAX_CUT_DEPTH {
                    Source::Scene {
                        scene_id: "a".into(),
                        take_id: "t1".into(),
                    }
                } else {
                    Source::Cut {
                        cut_id: format!("depth-{}", depth + 1),
                    }
                },
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 1,
            }],
        });
    }

    assert!(matches!(
        compile_cut(&project, "depth-0"),
        Err(CompileError::Cycle)
    ));
}

#[test]
fn nested_warnings_precede_item_warning() {
    let mut project = fixture();
    project.cuts[1].items[0].timing = Timing::Locked;
    project.cuts[1].items[0].slot_frames = 1;
    project.cuts[0].items[2].timing = Timing::Locked;
    project.cuts[0].items[2].slot_frames = 1;

    let compiled = compile_cut(&project, "final").unwrap();
    let nested = compiled
        .warnings
        .iter()
        .position(|warning| warning.starts_with("occ-alt-1:"))
        .unwrap();
    let own = compiled
        .warnings
        .iter()
        .position(|warning| warning.starts_with("occ-3:"))
        .unwrap();
    assert!(nested < own);
}

#[test]
fn nested_trim_shifts_source_in() {
    let mut project = fixture();
    project.cuts[0].items[2].in_frame = 10;
    project.cuts[0].items[2].out_frame = Some(30);

    let compiled = compile_cut(&project, "final").unwrap();
    assert_eq!(compiled.segments[2].source_in_frame, 10);
    assert_eq!(compiled.segments[2].start_frame, 96);
    assert_eq!(compiled.segments[2].end_frame, 116);
}

#[test]
fn sample_in_locked_gap_is_none() {
    let mut project = fixture();
    project.cuts[0].items[0].timing = Timing::Locked;
    project.cuts[0].items[0].slot_frames = 60;

    assert!(sample(&project, 55).unwrap().is_none());
}
