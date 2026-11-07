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
    let written = serde_json::to_string_pretty(&project).unwrap();
    let scene = written.find("\"id\": \"scene-1\"").unwrap();
    let title = written[scene..].find("\"title\"").unwrap();
    assert!(title > 0);
    assert!(!written.contains("\"action\": \"\""));
    assert!(!written.contains("\"refs\": []"));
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
    project.scenes[0].shots =
        std::iter::repeat_n(project.scenes[0].shots[0].clone(), 2001).collect();
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.contains("shots"))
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
    };
    assert!(
        validate(&project)
            .iter()
            .any(|issue| issue.field.ends_with("author.agent.name"))
    );
}
