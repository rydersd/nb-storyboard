use std::{
    thread,
    time::{Duration, Instant},
};

use storyboard_core::{
    Cut, Layer, LayerKind, MAX_CUT_DEPTH, Occurrence, Position, Project, Source, Timing,
    is_valid_id, validate,
};

fn fixture() -> Project {
    serde_json::from_str(include_str!("fixtures/small.json")).unwrap()
}

#[test]
fn fixture_round_trips() {
    let project = fixture();
    let serialized = serde_json::to_string(&project).unwrap();
    assert_eq!(
        serde_json::from_str::<Project>(&serialized).unwrap(),
        project
    );
}

#[test]
fn fixture_is_valid() {
    let result = validate(&fixture());
    assert!(result.is_ok(), "fixture validation issues: {result:#?}");
}

#[test]
fn unknown_layer_type_round_trips_as_box() {
    let layer: storyboard_core::Layer = serde_json::from_str(
        r##"{"id":"avatar","x":0.0,"y":0.0,"width":1.0,"height":1.0,"hidden":false,"label":"Lulu","type":"avatar","avatarId":"lulu"}"##,
    )
    .unwrap();
    assert_eq!(layer.kind, LayerKind::Box);

    let serialized = serde_json::to_value(layer).unwrap();
    assert_eq!(serialized["type"], "avatar");
    assert_eq!(serialized["avatarId"], "lulu");
}

#[test]
fn rejects_cut_cycle() {
    let mut project = fixture();
    project.cuts[1].items.push(storyboard_core::Occurrence {
        id: "occ-alt-3".into(),
        source: Source::Cut {
            cut_id: "final".into(),
        },
        in_frame: 0,
        out_frame: None,
        timing: storyboard_core::Timing::Ripple,
        slot_frames: 1,
    });
    let issues = validate(&project).unwrap_err();
    assert!(issues.iter().any(|issue| issue.path == "cuts/alt"));
    assert_eq!(
        issues
            .iter()
            .filter(|issue| issue.message == "cuts may not contain cycles")
            .count(),
        1
    );
}

#[test]
fn rejects_dangling_take() {
    let mut project = fixture();
    if let Source::Scene { take_id, .. } = &mut project.cuts[0].items[0].source {
        *take_id = "nope".into();
    }
    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.path == "cuts/final/items/0")
    );
}

#[test]
fn invalid_cut_id_is_err_not_panic() {
    let mut project = fixture();
    project.cuts[0].id = "invalid id".into();

    let issues = validate(&project).unwrap_err();
    assert!(issues.iter().any(|issue| issue.path == "cuts/0"));
}

#[test]
fn rejects_cut_too_long() {
    let mut project = fixture();
    project.cuts[0].items[0].timing = Timing::Locked;
    project.cuts[0].items[0].slot_frames = 24 * 36_000;
    project.cuts[0].items[1].timing = Timing::Locked;
    project.cuts[0].items[1].slot_frames = 1;

    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.message == "compiled cut exceeds the ten-hour limit")
    );
}

#[test]
fn rejects_trim_past_source() {
    let mut out_project = fixture();
    out_project.cuts[0].items[0].out_frame = Some(49);
    assert!(validate(&out_project).is_err());

    let mut in_project = fixture();
    in_project.cuts[0].items[0].in_frame = 48;
    assert!(validate(&in_project).is_err());
}

#[test]
fn rejects_empty_nested_cut_under_occurrence() {
    let mut project = fixture();
    project.cuts[1].items.clear();

    assert!(validate(&project).is_err());
}

#[test]
fn rejects_too_many_segments() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "many".into();
    project.cuts.push(Cut {
        id: "many".into(),
        name: "Many".into(),
        items: (0..1_000)
            .map(|index| Occurrence {
                id: format!("many-{index}"),
                source: Source::Scene {
                    scene_id: "a".into(),
                    take_id: "t1".into(),
                },
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 48,
            })
            .collect(),
    });
    let child_items = (0..11)
        .map(|index| Occurrence {
            id: format!("many-parent-{index}"),
            source: Source::Cut {
                cut_id: "many".into(),
            },
            in_frame: 0,
            out_frame: None,
            timing: Timing::Ripple,
            slot_frames: 48_000,
        })
        .collect();
    project.cuts.push(Cut {
        id: "many-parent".into(),
        name: "Many parent".into(),
        items: child_items,
    });

    let issues = validate(&project).unwrap_err();
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "compiled cut exceeds 10000 segments")
    );
}

#[test]
fn rejects_media_escape() {
    let mut project = fixture();
    let LayerKind::Image { src, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[2].kind
    else {
        panic!("fixture image layer changed")
    };
    *src = "assets/../x.png".into();
    assert!(validate(&project).is_err());
}

#[test]
fn rejects_absolute_media_path() {
    let mut project = fixture();
    let LayerKind::Image { src, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[2].kind
    else {
        panic!("fixture image layer changed")
    };
    *src = "/assets/a.png".into();
    assert!(validate(&project).is_err());
}

#[test]
fn rejects_css_injection() {
    let mut project = fixture();
    let LayerKind::Text { color, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[1].kind
    else {
        panic!("fixture text layer changed")
    };
    *color = "red;url(x)".into();
    assert!(validate(&project).is_err());
}

#[test]
fn rejects_unparseable_color() {
    let mut background = fixture();
    background.scenes[0].takes[0].body.keyframes[0].background = "not-a-color".into();

    let mut text = fixture();
    let LayerKind::Text { color, .. } =
        &mut text.scenes[0].takes[0].body.keyframes[0].layers[1].kind
    else {
        panic!("fixture text layer changed")
    };
    *color = "not-a-color".into();

    let mut solid = fixture();
    let LayerKind::Solid { fill } = &mut solid.scenes[0].takes[0].body.keyframes[0].layers[0].kind
    else {
        panic!("fixture solid layer changed")
    };
    *fill = "not-a-color".into();

    let mut sticky = fixture();
    sticky.stickies[0].color = "not-a-color".into();

    for project in [background, text, solid, sticky] {
        assert!(
            validate(&project)
                .unwrap_err()
                .iter()
                .any(|issue| issue.message.contains("color")),
            "unparseable color must be reported"
        );
    }
}

#[test]
fn rejects_oversized_font() {
    let mut project = fixture();
    let LayerKind::Text { font_size, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[1].kind
    else {
        panic!("fixture text layer changed")
    };
    *font_size = 4097.0;

    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| { issue.message == "text font_size must be no more than 4096" })
    );
}

#[test]
fn rejects_layer_beyond_limit() {
    for field in ["x", "y", "width", "height"] {
        let mut project = fixture();
        let layer = &mut project.scenes[0].takes[0].body.keyframes[0].layers[0];
        match field {
            "x" => layer.x = -1_000_001.0,
            "y" => layer.y = 1_000_001.0,
            "width" => layer.width = 1_000_001.0,
            "height" => layer.height = 1_000_001.0,
            _ => unreachable!(),
        }

        assert!(
            validate(&project)
                .unwrap_err()
                .iter()
                .any(|issue| { issue.message == "layer geometry must be within 1000000" }),
            "{field} must be bounded"
        );
    }
}

#[test]
fn rejects_oversized_sticky_author() {
    let mut project = fixture();
    project.stickies[0].author = storyboard_core::Author::Agent {
        name: "a".repeat(201),
    };

    assert!(validate(&project).unwrap_err().iter().any(|issue| {
        issue.path == "stickies/sticky-1"
            && issue.message == "agent author name must be between 1 and 200 bytes"
    }));
}

#[test]
fn rejects_bad_id() {
    let mut project = fixture();
    project.scenes[0].id = "__proto__".into();
    assert!(validate(&project).unwrap_err().iter().any(|issue| {
        issue.path == "scenes/0" && issue.message == "scene id must be unique and valid"
    }));
}

#[test]
fn rejects_id_shared_by_scene_and_sticky() {
    let mut project = fixture();
    project.stickies[0].id = "a".into();

    assert!(validate(&project).unwrap_err().iter().any(|issue| {
        issue.path == "stickies/a"
            && issue.message == "scene, cut, and sticky ids must be globally unique"
    }));
}

#[test]
fn id_grammar_cases() {
    assert!(is_valid_id("scene-1.2_x"));
    assert!(!is_valid_id(""));
    assert!(!is_valid_id("__proto__"));
    assert!(!is_valid_id("scene/id"));
}

#[test]
fn rejects_zoom_out_of_range() {
    let mut project = fixture();
    project.layout.viewport.zoom = 3.0;
    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.path == "layout/viewport")
    );
}

#[test]
fn rejects_sticky_pin_to_missing_keyframe() {
    let mut project = fixture();
    if let storyboard_core::Pin::Keyframe { id, .. } = &mut project.stickies[1].pinned_to {
        *id = "zz".into();
    }
    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.path == "stickies/sticky-2")
    );
}

#[test]
fn backdrop_with_caption_is_valid() {
    let mut project = fixture();
    let layers = &mut project.scenes[0].takes[0].body.keyframes[0].layers;
    layers[0].width = 1_000.0;
    layers[0].height = 1_000.0;
    layers[1].x = 10.0;
    layers[1].y = 10.0;

    assert!(validate(&project).is_ok());
}

#[test]
fn rejects_text_over_limit() {
    let valid = "é".repeat(20_000);
    let invalid = "é".repeat(20_001);
    let mut project = fixture();
    let take = &mut project.scenes[0].takes[0];
    take.body.text.voice = valid.clone();
    take.body.text.action = valid.clone();
    take.body.text.production = valid.clone();
    take.body.text.target = valid.clone();
    take.body.text.continuity = valid.clone();
    take.body.text.speaker = valid.clone();
    take.body.text.persona = valid.clone();
    take.body.text.status = valid.clone();
    let keyframe = &mut take.body.keyframes[0];
    keyframe.title = valid.clone();
    keyframe.direction = valid.clone();
    keyframe.layers[1].label = valid.clone();
    let LayerKind::Text { text, .. } = &mut keyframe.layers[1].kind else {
        panic!("fixture text layer changed")
    };
    *text = valid;
    assert!(validate(&project).is_ok());

    let take = &mut project.scenes[0].takes[0];
    take.body.text.voice = invalid.clone();
    take.body.text.action = invalid.clone();
    take.body.text.production = invalid.clone();
    take.body.text.target = invalid.clone();
    take.body.text.continuity = invalid.clone();
    take.body.text.speaker = invalid.clone();
    take.body.text.persona = invalid.clone();
    take.body.text.status = invalid.clone();
    let keyframe = &mut take.body.keyframes[0];
    keyframe.title = invalid.clone();
    keyframe.direction = invalid.clone();
    keyframe.layers[1].label = invalid.clone();
    let LayerKind::Text { text, .. } = &mut keyframe.layers[1].kind else {
        panic!("fixture text layer changed")
    };
    *text = invalid;

    let issues = validate(&project).unwrap_err();
    assert_eq!(
        issues
            .iter()
            .filter(|issue| issue.message == "text may not exceed 20000 characters")
            .count(),
        12
    );
}

#[test]
fn rejects_sticky_text_over_limit() {
    let valid = "é".repeat(20_000);
    let invalid = "é".repeat(20_001);
    let mut project = fixture();
    project.stickies[0].text = valid;
    assert!(validate(&project).is_ok());

    project.stickies[0].text = invalid;
    assert!(validate(&project).unwrap_err().iter().any(|issue| {
        issue.path == "stickies/sticky-1" && issue.message == "text may not exceed 20000 characters"
    }));
}

#[test]
fn deep_wide_cut_graph_rejects_too_many_segments_fast() {
    let mut project = fixture();
    project.root_cut = "wide-0".into();
    for depth in 0..MAX_CUT_DEPTH {
        let items = if depth + 1 == MAX_CUT_DEPTH {
            vec![Occurrence {
                id: format!("wide-{depth}-terminal"),
                source: Source::Scene {
                    scene_id: "a".into(),
                    take_id: "t1".into(),
                },
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 1,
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
    let issues = validate(&project).unwrap_err();
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "compiled cut exceeds 10000 segments")
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "cut validation took {:?}",
        started.elapsed()
    );
}

#[test]
fn worst_case_document_validates_in_bounded_time() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "wide-0".into();

    for chain in 0..5 {
        for depth in 0..MAX_CUT_DEPTH {
            let cut_index = chain * MAX_CUT_DEPTH + depth;
            let items = if depth + 1 == MAX_CUT_DEPTH {
                (0..1_000)
                    .map(|item| Occurrence {
                        id: format!("wide-{cut_index}-{item}"),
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
                (0..1_000)
                    .map(|item| Occurrence {
                        id: format!("wide-{cut_index}-{item}"),
                        source: Source::Cut {
                            cut_id: format!("wide-{}", cut_index + 1),
                        },
                        in_frame: 0,
                        out_frame: Some(1),
                        timing: Timing::Ripple,
                        slot_frames: 1,
                    })
                    .collect()
            };
            project.cuts.push(Cut {
                id: format!("wide-{cut_index}"),
                name: "Wide".into(),
                items,
            });
        }
    }

    let started = Instant::now();
    assert!(validate(&project).is_ok());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "validation took {:?}",
        started.elapsed()
    );
}

#[test]
fn rejects_cut_depth_over_limit_once() {
    let mut project = fixture();
    for depth in 0..=MAX_CUT_DEPTH {
        let source = if depth == MAX_CUT_DEPTH {
            Source::Scene {
                scene_id: "a".into(),
                take_id: "t1".into(),
            }
        } else {
            Source::Cut {
                cut_id: format!("depth-{}", depth + 1),
            }
        };
        project.cuts.push(Cut {
            id: format!("depth-{depth}"),
            name: "Depth".into(),
            items: vec![Occurrence {
                id: format!("depth-occ-{depth}"),
                source,
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 1,
            }],
        });
    }

    let issues = validate(&project).unwrap_err();
    assert_eq!(
        issues
            .iter()
            .filter(|issue| issue.message == "cuts may not exceed 20 nesting levels")
            .count(),
        1
    );
}

#[test]
fn rejects_occurrence_with_scene_and_cut() {
    let occurrence = serde_json::json!({
        "id": "occ-both",
        "scene_id": "a",
        "take_id": "t1",
        "cut_id": "alt",
        "in_frame": 0,
        "out_frame": null,
        "timing": "ripple",
        "slot_frames": 1
    });
    let error = serde_json::from_value::<Occurrence>(occurrence).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("exactly scene_id + take_id or cut_id")
    );
}

#[test]
fn rejects_unsafe_fields_on_unknown_layer() {
    let layer: Layer = serde_json::from_str(
        r##"{"id":"pulse","x":0.0,"y":0.0,"width":1.0,"height":1.0,"hidden":false,"label":"Pulse","type":"pulse","fill":"red;url(x)","src":"../../secret"}"##,
    )
    .unwrap();
    let mut project = fixture();
    project.scenes[0].takes[0].body.keyframes[0].layers[0] = layer;

    let issues = validate(&project).unwrap_err();
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "layer style contains unsafe CSS")
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "layer source must be project-contained media")
    );
}

#[test]
fn rejects_non_string_style_on_unknown_layer() {
    let layer: Layer = serde_json::from_str(
        r##"{"id":"pulse","x":0.0,"y":0.0,"width":1.0,"height":1.0,"hidden":false,"label":"Pulse","type":"pulse","fill":["red;url(x)"],"src":["assets/a.png"]}"##,
    )
    .unwrap();
    let mut project = fixture();
    project.scenes[0].takes[0].body.keyframes[0].layers[0] = layer;

    let issues = validate(&project).unwrap_err();
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "layer style must be a string")
    );
    assert!(
        issues
            .iter()
            .any(|issue| issue.message == "layer source must be a string")
    );
}

#[test]
fn rejects_unsafe_extra_style_keys_on_known_layer() {
    for key in [
        "color",
        "fill",
        "fontWeight",
        "textAlign",
        "objectFit",
        "objectPosition",
    ] {
        let mut project = fixture();
        project.scenes[0].takes[0].body.keyframes[0].layers[0]
            .extra
            .insert(key.into(), serde_json::json!("red;url(x)"));
        assert!(validate(&project).is_err(), "{key} was accepted");
    }
}

#[test]
fn rejects_box_without_type() {
    let mut project = fixture();
    let layer = &mut project.scenes[0].takes[0].body.keyframes[0].layers[0];
    layer.kind = LayerKind::Box;
    layer.extra.clear();

    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.message == "box layers require a type")
    );
}

#[test]
fn position_key_need_not_match_a_node() {
    let mut project = fixture();
    project
        .layout
        .positions
        .insert("floating".into(), Position { x: 1.0, y: -1.0 });
    assert!(validate(&project).is_ok());
}

#[test]
fn rejects_invalid_rfc3339_date() {
    let mut project = fixture();
    project.stickies[0].created = "2026-02-31T00:00:00Z".into();
    assert!(
        validate(&project)
            .unwrap_err()
            .iter()
            .any(|issue| issue.message == "sticky created must be RFC 3339")
    );
}

#[test]
fn rejects_sticky_position_out_of_range() {
    let mut project = fixture();
    project.stickies[0].x = 100_001.0;
    assert!(validate(&project).is_err());
}

#[test]
fn long_cut_chain_returns_err() {
    let mut project = fixture();
    project.cuts.clear();
    project.root_cut = "chain-0".into();
    project.cuts.reserve(100_000);
    for depth in 0..100_000 {
        let source = if depth + 1 == 100_000 {
            Source::Scene {
                scene_id: "a".into(),
                take_id: "t1".into(),
            }
        } else {
            Source::Cut {
                cut_id: format!("chain-{}", depth + 1),
            }
        };
        project.cuts.push(Cut {
            id: format!("chain-{depth}"),
            name: "Chain".into(),
            items: vec![Occurrence {
                id: format!("chain-occ-{depth}"),
                source,
                in_frame: 0,
                out_frame: None,
                timing: Timing::Ripple,
                slot_frames: 1,
            }],
        });
    }

    let result = thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || validate(&project))
        .unwrap()
        .join()
        .expect("validation thread panicked");
    assert!(result.is_err());
}
