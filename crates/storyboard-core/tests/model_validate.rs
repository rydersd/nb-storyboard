use storyboard_core::{Project, validate};

const SMALL: &str = include_str!("fixtures/small.json");

fn fixture() -> Project {
    serde_json::from_str(SMALL).expect("the small fixture is a project")
}

#[test]
fn model_round_trips_fixture_exactly() {
    let project = fixture();
    assert_eq!(project.to_pretty_json().unwrap(), SMALL.trim_end());
}

#[test]
fn model_keeps_unknown_fields_everywhere() {
    let mut value: serde_json::Value = serde_json::from_str(SMALL).unwrap();
    value["project_future"] = serde_json::json!("project");
    value["format"]["format_future"] = serde_json::json!("format");
    value["scenes"][0]["scene_future"] = serde_json::json!("scene");
    value["scenes"][0]["shots"][0]["shot_future"] = serde_json::json!("shot");
    value["scenes"][0]["shots"][0]["takes"][0]["take_future"] = serde_json::json!("take");
    value["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["panel_future"] =
        serde_json::json!("panel");
    value["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["layers"][0]["layer_future"] =
        serde_json::json!("layer");
    value["cuts"][0]["cut_future"] = serde_json::json!("cut");
    value["cuts"][0]["clips"][0]["clip_future"] = serde_json::json!("clip");
    value["cuts"][0]["clips"][0]["source"]["shot"]["source_future"] = serde_json::json!("source");
    value["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["strokes"][0]["stroke_future"] =
        serde_json::json!("stroke");
    value["stickies"][0]["sticky_future"] = serde_json::json!("sticky");
    value["layout"]["layout_future"] = serde_json::json!("layout");
    value["layout"]["positions"]["shot-1"]["position_future"] = serde_json::json!("position");

    let project: Project = serde_json::from_value(value).unwrap();
    let written = serde_json::to_value(project).unwrap();
    for key in ["project_future", "scenes", "cuts", "stickies", "layout"] {
        assert!(written.get(key).is_some(), "missing {key}");
    }
    assert_eq!(written["project_future"], "project");
    assert_eq!(written["format"]["format_future"], "format");
    assert_eq!(written["scenes"][0]["scene_future"], "scene");
    assert_eq!(written["scenes"][0]["shots"][0]["shot_future"], "shot");
    assert_eq!(
        written["scenes"][0]["shots"][0]["takes"][0]["take_future"],
        "take"
    );
    assert_eq!(
        written["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["panel_future"],
        "panel"
    );
    assert_eq!(
        written["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["layers"][0]["layer_future"],
        "layer"
    );
    assert_eq!(written["cuts"][0]["cut_future"], "cut");
    assert_eq!(written["cuts"][0]["clips"][0]["clip_future"], "clip");
    assert_eq!(
        written["cuts"][0]["clips"][0]["source"]["shot"]["source_future"],
        "source"
    );
    assert_eq!(
        written["scenes"][0]["shots"][0]["takes"][0]["panels"][0]["strokes"][0]["stroke_future"],
        "stroke"
    );
    assert_eq!(written["stickies"][0]["sticky_future"], "sticky");
    assert_eq!(written["layout"]["layout_future"], "layout");
    assert_eq!(
        written["layout"]["positions"]["shot-1"]["position_future"],
        "position"
    );
}

#[test]
fn model_writes_id_first_and_omits_empty() {
    let project = fixture();
    let written = project.to_pretty_json().unwrap();
    let scene = written.find("\"id\": \"scene-1\"").unwrap();
    let title = scene + written[scene..].find("\"title\"").unwrap();
    assert!(scene < title, "scene id must precede its title");
    assert!(!written.contains("\"action\": \"\""));
    assert!(!written.contains("\"refs\": []"));
    assert!(!written.contains("\"layers\": []"));
}

#[test]
fn model_strings_round_trip_byte_identically_across_repeated_saves() {
    let input = SMALL.replace("\"Small\"", "\"Café — see [1, 2] and [3 4]\"");
    let first: Project = serde_json::from_str(&input).unwrap();
    let once = first.to_pretty_json().unwrap();
    let twice = serde_json::from_str::<Project>(&once)
        .unwrap()
        .to_pretty_json()
        .unwrap();
    assert_eq!(once, twice);
    assert!(once.contains("Café — see [1, 2] and [3 4]"));
}

#[test]
fn model_preserves_unknown_fields_in_order_with_exact_values() {
    let input = SMALL.replacen(
        "\"height\": 900\n  },",
        "\"height\": 900,\n    \"future_first\": 123456789012345678901234567890,\n    \"future_second\": {\"z\": 1, \"a\": 2}\n  },",
        1,
    )
    .replacen("\"x\": 0.0", "\"x\": 1.25", 1);
    let project: Project = serde_json::from_str(&input).unwrap();
    assert_eq!(
        project.scenes[0].shots[0].takes[0].panels[0].layers[0].x,
        1.25
    );
    let written = project.to_pretty_json().unwrap();
    let width = written.find("\"width\"").unwrap();
    let height = written.find("\"height\"").unwrap();
    let first = written.find("\"future_first\"").unwrap();
    let second = written.find("\"future_second\"").unwrap();
    assert!(width < height && height < first && first < second);
    assert!(written.contains("123456789012345678901234567890"));
    let written: serde_json::Value = serde_json::from_str(&written).unwrap();
    let nested = written["format"]["future_second"].as_object().unwrap();
    assert_eq!(nested.keys().collect::<Vec<_>>(), vec!["z", "a"]);
}

#[test]
fn model_keeps_unknown_fields_on_variant_and_nested_objects() {
    let input = SMALL
        .replacen(
            "\"shot\": {\n              \"shot\": \"shot-1\"\n            }",
            "\"shot\": {\n              \"shot\": \"shot-1\",\n              \"source_future\": 1\n            },\n            \"source_future\": 2",
            1,
        )
        .replacen(
            "\"author\": \"human\"",
            "\"author\": {\"agent\": {\"name\": \"x\", \"future\": 3}, \"author_future\": 4}",
            1,
        )
        .replacen(
            "\"fill\": \"#222222\"",
            "\"fill\": \"#222222\",\n                      \"crop\": {\"x\": 0.0, \"y\": 0.0, \"width\": 1.0, \"height\": 1.0, \"crop_future\": 6},\n                      \"layer_future\": 5",
            1,
        )
        .replacen(
            "\"cut\": {\n              \"cut\": \"cut-alt\"\n            }",
            "\"cut\": {\n              \"cut\": \"cut-alt\",\n              \"cut_source_future\": 7\n            }",
            1,
        );
    let project: Project = serde_json::from_str(&input).unwrap();
    let written = project.to_pretty_json().unwrap();
    for field in [
        "source_future",
        "author_future",
        "\"future\": 3",
        "layer_future",
        "crop_future",
        "cut_source_future",
    ] {
        assert!(written.contains(field), "missing {field}: {written}");
    }
}

#[test]
fn validate_reports_all_issues_at_once() {
    let mut project = fixture();
    project.fps = 26;
    project.format.width = 0;
    project.scenes[0].id = "bad id".into();
    let issues = validate(&project);
    assert!(issues.len() >= 3, "issues: {issues:?}");
}

#[test]
fn validate_names_valid_options() {
    let mut project = fixture();
    project.fps = 26;
    let issue = validate(&project)
        .into_iter()
        .find(|issue| issue.field == "fps")
        .expect("fps issue");
    assert_eq!(issue.valid, vec!["24", "25", "30", "60"]);
}

#[test]
fn validate_limit_scenes() {
    let mut project = fixture();
    project.scenes = std::iter::repeat_n(project.scenes[0].clone(), 501).collect();
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field == "scenes")
    );
}

#[test]
fn validate_limit_shots() {
    let mut project = fixture();
    let shot = project.scenes[0].shots[0].clone();
    project.scenes[0].shots = (0..1001)
        .map(|index| {
            let mut shot = shot.clone();
            shot.id = format!("first-{index}");
            shot
        })
        .collect();
    project.scenes[1].shots = (0..1000)
        .map(|index| {
            let mut shot = shot.clone();
            shot.id = format!("second-{index}");
            shot
        })
        .collect();
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field == "shots")
    );
}

#[test]
fn validate_limit_takes() {
    let mut project = fixture();
    project.scenes[0].shots[0].takes =
        std::iter::repeat_n(project.scenes[0].shots[0].takes[0].clone(), 101).collect();
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.contains("takes"))
    );
}

#[test]
fn validate_limit_cuts() {
    let mut project = fixture();
    project.cuts = std::iter::repeat_n(project.cuts[0].clone(), 101).collect();
    assert!(validate(&project).iter().any(|issue| issue.field == "cuts"));
}

#[test]
fn validate_limit_clips() {
    let mut project = fixture();
    project.cuts[0].clips = std::iter::repeat_n(project.cuts[0].clips[0].clone(), 1001).collect();
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.contains("clips"))
    );
}

#[test]
fn validate_limit_shot_duration() {
    let mut project = fixture();
    project.scenes[0].shots[0].duration = 3601.0;
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with("duration"))
    );
}

#[test]
fn validate_limit_format() {
    let mut project = fixture();
    project.format.width = 8193;
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field == "format.width")
    );
}

#[test]
fn validate_format_minimum_and_positions_limit() {
    let mut project = fixture();
    project.format.width = 0;
    project.layout.positions.get_mut("shot-1").unwrap().x = 100_001.0;
    let issues = validate(&project);
    assert!(issues.iter().any(|issue| issue.field == "format.width"));
    assert!(
        issues
            .iter()
            .any(|issue| issue.field == "layout.positions.shot-1.x")
    );
}

#[test]
fn validate_limit_geometry() {
    let mut project = fixture();
    project.scenes[0].shots[0].takes[0].panels[0].layers[0].x = 1_000_001.0;
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with(".x"))
    );
}

#[test]
fn validate_limit_text() {
    let mut project = fixture();
    project.scenes[0].shots[0].action = "x".repeat(20_001);
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with("action"))
    );
}

#[test]
fn validate_text_and_paths_count_characters_not_bytes() {
    let mut project = fixture();
    project.title = "é".repeat(20_000);
    project.scenes[0].title = "é".repeat(20_000);
    project.scenes[0].shots[0].refs = vec!["é".repeat(1_000)];
    let issues = validate(&project);
    assert!(!issues.iter().any(|issue| issue.field == "title"));
    assert!(!issues.iter().any(|issue| issue.field == "scenes[0].title"));
    assert!(
        !issues
            .iter()
            .any(|issue| issue.field == "scenes[0].shots[0].refs[0]")
    );
}

#[test]
fn validate_every_text_field_and_crop_geometry() {
    let mut project = fixture();
    project.title = "x".repeat(20_001);
    project.scenes[0].title = "x".repeat(20_001);
    let layer = &mut project.scenes[0].shots[0].takes[0].panels[0].layers[0];
    layer.crop = Some(storyboard_core::Crop {
        x: 0.0,
        y: 0.0,
        width: 1_000_001.0,
        height: 1.0,
        extra: Default::default(),
    });
    let issues = validate(&project);
    assert!(issues.iter().any(|issue| issue.field == "title"));
    assert!(issues.iter().any(|issue| issue.field == "scenes[0].title"));
    assert!(
        issues
            .iter()
            .any(|issue| issue.field.ends_with("crop.width"))
    );
}

#[test]
fn validate_ids_and_paths_have_hard_limits() {
    let mut project = fixture();
    project.scenes[0].id = "x".repeat(161);
    project.scenes[0].shots[0].refs = vec!["a".repeat(1001)];
    let issues = validate(&project);
    assert!(issues.iter().any(|issue| issue.field == "scenes[0].id"));
    assert!(
        issues
            .iter()
            .any(|issue| issue.field == "scenes[0].shots[0].refs[0]")
    );
}

#[test]
fn validate_limit_font_size() {
    let mut project = fixture();
    project.scenes[0].shots[0].takes[0].panels[0].layers[0].font_size = Some(4097.0);
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with("font_size"))
    );
}

#[test]
fn validate_limit_author_name() {
    let mut project = fixture();
    project.stickies[0].author = storyboard_core::Author::Agent {
        agent: storyboard_core::AgentAuthor {
            name: "x".repeat(201),
            extra: Default::default(),
        },
        extra: Default::default(),
    };
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with("author.agent.name"))
    );
}

#[test]
fn stroke_points_stay_on_one_line_at_any_length() {
    let mut project = fixture();
    project.scenes[0].shots[0].takes[0].panels[0].strokes[0].points =
        (0..100).map(|value| [value as f64, value as f64]).collect();
    let written = project.to_pretty_json().unwrap();
    let points = written
        .lines()
        .find(|line| line.contains("\"points\""))
        .expect("points line");
    assert!(points.contains("[99.0,99.0]"));
}

#[test]
fn validate_references_and_reference_options() {
    let mut project: Project = serde_json::from_str(&SMALL.replace(
        "\"pin\": \"panel:shot-1/take-1/panel-1\"",
        "\"pin\": \"panel:shot-1/take-1/missing\"",
    ))
    .unwrap();
    project.scenes[0].shots[0].selected_take.clear();
    if let storyboard_core::ClipSource::Shot(source) = &mut project.cuts[0].clips[0].source {
        source.take = Some("take-3".into());
    }
    project.stickies[0].reply_to = Some("missing-sticky".into());
    project.cuts[0].clips[1].source =
        storyboard_core::ClipSource::Cut(storyboard_core::CutSource {
            cut: "missing-cut".into(),
            extra: Default::default(),
            source_extra: Default::default(),
        });
    project.active_cut = Some("missing-active".into());
    let issues = validate(&project);
    for field in [
        "scenes[0].shots[0].selected_take",
        "cuts[0].clips[0].source.shot.take",
        "stickies[0].pin",
        "stickies[0].reply_to",
        "cuts[0].clips[1].source.cut",
        "active_cut",
    ] {
        let issue = issues
            .iter()
            .find(|issue| issue.field == field)
            .expect(field);
        assert!(!issue.valid.is_empty(), "{field} must name valid options");
    }
}

#[test]
fn validate_utc_colors_and_required_layer_values() {
    let mut project = fixture();
    project.stickies[0].created = "2026-11-07T00:00:00-08:00".into();
    let panel = &mut project.scenes[0].shots[0].takes[0].panels[0];
    panel.strokes[0].color.clear();
    panel.layers[0].fill = Some(String::new());
    let mut image = panel.layers[0].clone();
    image.id = "image-layer".into();
    image.layer_type = "image".into();
    image.src = None;
    panel.layers.push(image);
    let issues = validate(&project);
    for field in [
        "stickies[0].created",
        "scenes[0].shots[0].takes[0].panels[0].strokes[0].color",
        "scenes[0].shots[0].takes[0].panels[0].layers[0].fill",
        "scenes[0].shots[0].takes[0].panels[0].layers[1].src",
    ] {
        assert!(
            issues.iter().any(|issue| issue.field == field),
            "missing {field}"
        );
    }
}

#[test]
fn validate_clip_bounds_slot_opacity_and_size() {
    let mut project = fixture();
    let clip = &mut project.cuts[0].clips[0];
    clip.in_frame = 10;
    clip.out_frame = Some(9);
    clip.slot = Some(0);
    let layer = &mut project.scenes[0].shots[0].takes[0].panels[0].layers[0];
    layer.opacity = 1.1;
    layer.width = -1.0;
    layer.height = -1.0;
    let issues = validate(&project);
    for suffix in [".in", ".slot", ".opacity", ".width", ".height"] {
        assert!(
            issues.iter().any(|issue| issue.field.ends_with(suffix)),
            "missing {suffix}"
        );
    }
}
