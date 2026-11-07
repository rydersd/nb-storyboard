use serde_json::json;
use storyboard_core::{
    Author, Fit, LayerKind, Op, Pin, Project, Rect, Sticky, StickyFilter, StickyKind, apply, cut,
    frame, project, scene, stickies, validate,
};

fn fixture() -> Project {
    serde_json::from_str(include_str!("fixtures/small.json")).expect("fixture parses")
}

fn sticky(id: &str, pin: Pin, kind: StickyKind) -> Sticky {
    Sticky {
        id: id.into(),
        text: "Direction".into(),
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

fn assert_valid(project_data: &Project) {
    assert!(validate(project_data).is_ok());
}

fn project_with_locked_nested_cut(in_frame: u64, out_frame: Option<u64>) -> Project {
    let mut project_data = fixture();
    project_data.cuts[1].items[0].timing = storyboard_core::Timing::Locked;
    project_data.cuts[1].items[0].slot_frames = 100;
    project_data.cuts[0].items[2].in_frame = in_frame;
    project_data.cuts[0].items[2].out_frame = out_frame;
    project_data
}

#[test]
fn describe_project_counts() {
    let project_data = fixture();
    assert_valid(&project_data);
    let description = project(&project_data);

    assert_eq!(description["unresolved_stickies"], 2);
    assert_eq!(description["cuts"][0]["frames"], 192);
    assert_eq!(description["project_stickies"], json!([]));
}

#[test]
fn describe_cut_lists_nested_and_stickies() {
    let mut project_data = fixture();
    project_data.stickies.push(sticky(
        "sticky-occurrence",
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-1".into(),
        },
        StickyKind::Question,
    ));
    assert_valid(&project_data);

    let description = cut(&project_data, "final").expect("cut describes");

    assert_eq!(description["items"][2]["nested_cut"], "alt");
    assert_eq!(
        description["items"][0]["stickies"][0]["id"],
        "sticky-occurrence"
    );
}

#[test]
fn describe_scene_used_in() {
    let project_data = fixture();
    assert_valid(&project_data);
    let description = scene(&project_data, "a").expect("scene describes");

    assert_eq!(description["used_in"], json!(["final", "alt"]));
    assert_eq!(description["stickies"][0]["id"], "sticky-1");
}

#[test]
fn describe_frame_collects_stickies() {
    let mut project_data = fixture();
    project_data.stickies.push(sticky(
        "sticky-occurrence",
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-1".into(),
        },
        StickyKind::Question,
    ));
    project_data
        .stickies
        .push(sticky("sticky-project", Pin::None, StickyKind::Direction));
    assert_valid(&project_data);

    let description = frame(&project_data, "a", "t1", "k1").expect("frame describes");

    assert_eq!(description["stickies"]["keyframe"][0]["id"], "sticky-2");
    assert_eq!(description["stickies"]["scene"][0]["id"], "sticky-1");
    assert_eq!(
        description["stickies"]["project"][0]["id"],
        "sticky-project"
    );
    assert_eq!(
        description["stickies"]["occurrences"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(description["stickies"]["occurrences"][0]["cut"], "final");
    assert_eq!(
        description["stickies"]["occurrences"][0]["occurrence"],
        "occ-1"
    );
    assert_eq!(
        description["stickies"]["occurrences"][0]["stickies"][0]["id"],
        "sticky-occurrence"
    );
}

#[test]
fn describe_frame_layer_shape() {
    let mut project_data = fixture();
    let avatar = &mut project_data.scenes[0].takes[0].body.keyframes[0].layers[0];
    avatar.kind = LayerKind::Box;
    avatar.extra.insert("type".into(), json!("avatar"));
    avatar.extra.insert("legacy_id".into(), json!("avatar-7"));
    assert_valid(&project_data);

    let description = frame(&project_data, "a", "t1", "k1").expect("frame describes");

    assert_eq!(description["layers"][1]["text"], "A");
    assert!(description["layers"][1].get("src").is_none());
    assert_eq!(description["layers"][0]["type"], "avatar");
    assert_eq!(description["layers"][0]["extra"]["type"], "avatar");
    assert_eq!(description["layers"][0]["extra"]["legacy_id"], "avatar-7");
}

#[test]
fn describe_frame_exposes_layer_style() {
    let mut project_data = fixture();
    let layers = &mut project_data.scenes[0].takes[0].body.keyframes[0].layers;
    let LayerKind::Image { fit, crop, .. } = &mut layers[2].kind else {
        panic!("fixture image layer changed")
    };
    *fit = Fit::Cover;
    *crop = Some(Rect {
        x: 1.0,
        y: 2.0,
        width: 3.0,
        height: 4.0,
    });
    layers[0].extra.insert("legacy".into(), json!(true));
    assert_valid(&project_data);

    let description = frame(&project_data, "a", "t1", "k1").expect("frame describes");

    assert_eq!(description["layers"][0]["fill"], "#222222");
    assert_eq!(description["layers"][0]["label"], "Backdrop");
    assert_eq!(description["layers"][0]["extra"]["legacy"], true);
    assert_eq!(description["layers"][1]["font_size"], 24.0);
    assert_eq!(description["layers"][1]["weight"], "regular");
    assert_eq!(description["layers"][1]["align"], "left");
    assert_eq!(description["layers"][1]["color"], "#ffffff");
    assert_eq!(description["layers"][2]["fit"], "cover");
    assert_eq!(
        description["layers"][2]["crop"],
        json!({ "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 })
    );
}

#[test]
fn describe_frame_excludes_unpinned_non_direction_sticky() {
    let mut project_data = fixture();
    project_data
        .stickies
        .push(sticky("project-note", Pin::None, StickyKind::Note));
    assert_valid(&project_data);

    let description = frame(&project_data, "a", "t1", "k1").expect("frame describes");

    assert_eq!(description["stickies"]["project"], json!([]));
}

#[test]
fn stickies_filter_by_kind_and_resolved() {
    let mut project_data = fixture();
    project_data.stickies[0].resolved = true;
    project_data.stickies.push(sticky(
        "sticky-resolved-note",
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-1".into(),
        },
        StickyKind::Note,
    ));
    project_data.stickies[2].resolved = true;
    project_data.stickies[2].author = Author::Agent { name: "Ada".into() };
    project_data.stickies.push(sticky(
        "sticky-unresolved-direction",
        Pin::None,
        StickyKind::Direction,
    ));
    project_data.stickies[3].author = Author::Agent { name: "Bea".into() };
    assert_valid(&project_data);

    let resolved_note = stickies(
        &project_data,
        &StickyFilter {
            kind: Some(StickyKind::Note),
            author: None,
            pinned: None,
            resolved: Some(true),
        },
    );
    assert_eq!(resolved_note[0]["id"], "sticky-resolved-note");

    let unresolved_direction = stickies(
        &project_data,
        &StickyFilter {
            kind: Some(StickyKind::Direction),
            author: None,
            pinned: None,
            resolved: Some(false),
        },
    );
    assert_eq!(unresolved_direction[0]["id"], "sticky-unresolved-direction");

    let by_author = stickies(
        &project_data,
        &StickyFilter {
            kind: None,
            author: Some(Author::Agent { name: "Bea".into() }),
            pinned: None,
            resolved: None,
        },
    );
    assert_eq!(by_author[0]["id"], "sticky-unresolved-direction");

    let by_pin = stickies(
        &project_data,
        &StickyFilter {
            kind: None,
            author: None,
            pinned: Some(Pin::Occurrence {
                cut: "final".into(),
                id: "occ-1".into(),
            }),
            resolved: Some(true),
        },
    );
    assert_eq!(by_pin[0]["id"], "sticky-resolved-note");

    let default_unresolved = stickies(&project_data, &StickyFilter::default());
    assert_eq!(
        default_unresolved
            .as_array()
            .expect("sticky list")
            .iter()
            .map(|sticky| sticky["id"].as_str().expect("sticky id"))
            .collect::<Vec<_>>(),
        vec!["sticky-2", "sticky-unresolved-direction"]
    );
}

#[test]
fn resolved_stickies_hidden_from_describe() {
    let mut project_data = fixture();
    project_data.stickies[0].resolved = true;
    project_data.stickies[1].resolved = true;
    project_data.stickies.push(sticky(
        "sticky-resolved-occurrence",
        Pin::Occurrence {
            cut: "final".into(),
            id: "occ-1".into(),
        },
        StickyKind::Note,
    ));
    project_data.stickies[2].resolved = true;
    project_data.stickies.push(sticky(
        "sticky-resolved-project",
        Pin::None,
        StickyKind::Direction,
    ));
    project_data.stickies[3].resolved = true;
    assert_valid(&project_data);

    assert_eq!(project(&project_data)["unresolved_stickies"], 0);
    assert_eq!(project(&project_data)["project_stickies"], json!([]));
    assert_eq!(
        cut(&project_data, "final").expect("cut describes")["items"][0]["stickies"],
        json!([])
    );
    assert_eq!(
        scene(&project_data, "a").expect("scene describes")["stickies"],
        json!([])
    );
    let frame_stickies =
        &frame(&project_data, "a", "t1", "k1").expect("frame describes")["stickies"];
    assert_eq!(frame_stickies["keyframe"], json!([]));
    assert_eq!(frame_stickies["scene"], json!([]));
    assert_eq!(frame_stickies["project"], json!([]));
    assert_eq!(frame_stickies["occurrences"][0]["stickies"], json!([]));
}

#[test]
fn describe_item_frames_with_locked_slot_in_nested_cut() {
    let in_sixty = project_with_locked_nested_cut(60, None);
    assert_valid(&in_sixty);
    let description = cut(&in_sixty, "final").expect("cut describes");
    assert_eq!(description["items"][1]["frames"], 48);
    assert_eq!(description["items"][2]["frames"], 88);

    let in_sixty_out_ninety = project_with_locked_nested_cut(60, Some(90));
    assert_valid(&in_sixty_out_ninety);
    let description = cut(&in_sixty_out_ninety, "final").expect("cut describes");
    assert_eq!(description["items"][1]["frames"], 48);
    assert_eq!(description["items"][2]["frames"], 30);

    let mut in_middle = project_with_locked_nested_cut(60, None);
    let nested = in_middle.cuts[0].items.remove(2);
    in_middle.cuts[0].items.insert(1, nested);
    assert_valid(&in_middle);
    let description = cut(&in_middle, "final").expect("cut describes");
    assert_eq!(description["items"][0]["id"], "occ-1");
    assert_eq!(description["items"][0]["frames"], 48);
    assert_eq!(description["items"][1]["id"], "occ-3");
    assert_eq!(description["items"][1]["frames"], 88);
    assert_eq!(description["items"][2]["id"], "occ-2");
    assert_eq!(description["items"][2]["frames"], 48);
}

#[test]
fn describe_item_frames_sum_to_total() {
    let mut in_middle = project_with_locked_nested_cut(60, None);
    let nested = in_middle.cuts[0].items.remove(2);
    in_middle.cuts[0].items.insert(1, nested);
    let projects = [
        fixture(),
        project_with_locked_nested_cut(60, None),
        project_with_locked_nested_cut(60, Some(90)),
        in_middle,
    ];

    for project_data in projects {
        assert_valid(&project_data);
        for cut_data in &project_data.cuts {
            let description = cut(&project_data, &cut_data.id).expect("cut describes");
            let item_frames = description["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| item["frames"].as_u64().expect("item frames"))
                .sum::<u64>();
            assert_eq!(item_frames, description["total_frames"]);
        }
    }
}

#[test]
fn describe_project_lists_sticky_unpinned_by_keyframe_removal() {
    let mut project_data = fixture();
    apply(
        &mut project_data,
        &Op::RemoveKeyframe {
            scene_id: "a".into(),
            take_id: "t1".into(),
            keyframe_id: "k1".into(),
        },
    )
    .expect("keyframe removes");
    assert_valid(&project_data);

    assert_eq!(
        project(&project_data)["project_stickies"][0]["id"],
        "sticky-2"
    );
}

#[test]
fn describe_project_reports_compile_errors_without_zero_frames() {
    let mut project_data = fixture();
    project_data.cuts[0].items[0].out_frame = Some(49);
    assert!(validate(&project_data).is_err());

    let description = project(&project_data);
    assert!(description["cuts"][0].get("error").is_some());
    assert!(description["cuts"][0]["frames"].is_null());
    assert_eq!(description["cuts"][1]["frames"], 96);
    assert!(description["cuts"][1].get("error").is_none());
}

#[test]
fn describe_handles_nested_cut_without_out_frame() {
    let mut project_data = fixture();
    project_data.cuts[0].items[2].out_frame = None;

    assert!(validate(&project_data).is_ok());

    let nested = cut(&project_data, "final").expect("nested cut describes");
    assert_eq!(nested["items"][2]["nested_cut"], "alt");
}

#[test]
fn describe_handles_empty_cut() {
    let mut project_data = fixture();
    project_data.cuts[0].items.remove(2);
    project_data.cuts[1].items.clear();

    assert!(validate(&project_data).is_ok());

    let empty = cut(&project_data, "alt").expect("empty cut describes");
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["total_frames"], 0);
}

#[test]
fn describe_handles_unused_scene() {
    let mut project_data = fixture();
    project_data.cuts[0].items.remove(2);
    project_data.cuts[1].items.clear();

    assert!(validate(&project_data).is_ok());

    let description = scene(&project_data, "c").expect("unused scene describes");
    assert_eq!(description["used_in"], json!([]));
}
