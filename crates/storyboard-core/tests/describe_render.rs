use std::path::Path;

use storyboard_core::{
    Layer, Project, RenderMode, Stroke, compile_story, describe_panel, describe_project,
    describe_sequence, render_cut_sheet, render_panel,
};

const SMALL: &str = include_str!("fixtures/small.json");

fn fixture() -> Project {
    serde_json::from_str(SMALL).expect("fixture is a project")
}

fn panel(project: &mut Project, shot: usize) -> &mut storyboard_core::Panel {
    &mut project.scenes[if shot < 2 { 0 } else { 1 }].shots[shot % 2].takes[0].panels[0]
}

fn rgba(rendered: &storyboard_core::Rendered) -> image::RgbaImage {
    image::load_from_memory(&rendered.png)
        .expect("PNG decodes")
        .to_rgba8()
}

#[test]
fn describe_panel_names_its_story_context() {
    let project = fixture();
    let description = describe_panel(&project, "shot-1", "take-1", "panel-1").unwrap();
    assert!(description.contains("Arrival"));
    assert!(description.contains("Door"));
    assert!(description.contains("Door opens"));
}

#[test]
fn describe_panel_includes_direction() {
    let mut project = fixture();
    panel(&mut project, 0).direction = "Push through the doorway.".into();
    let description = describe_panel(&project, "shot-1", "take-1", "panel-1").unwrap();
    assert!(description.contains("Push through the doorway."));
}

#[test]
fn describe_project_and_sequence_are_readable() {
    let project = fixture();
    assert!(describe_project(&project).contains("4 shots"));
    let compiled = compile_story(&project).unwrap();
    let description = describe_sequence(&compiled);
    assert!(description.contains("shot-1"));
    assert!(description.contains("frames"));
}

#[test]
fn render_empty_panel_is_visible() {
    let project = fixture();
    let rendered = render_panel(
        &project,
        Path::new("."),
        "shot-1",
        "take-2",
        "panel-2",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    let pixels = rgba(&rendered);
    assert!(pixels.pixels().any(|pixel| pixel.0[..3] != [0, 0, 0]));
}

#[test]
fn render_missing_source_keeps_the_rest() {
    let mut project = fixture();
    let panel = panel(&mut project, 0);
    panel.layers.push(Layer {
        id: "missing-image".into(),
        layer_type: "image".into(),
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
        opacity: 1.0,
        hidden: false,
        label: "Missing source".into(),
        src: Some("sources/nope.png".into()),
        fit: Some("contain".into()),
        crop: None,
        text: None,
        font_size: None,
        weight: None,
        align: None,
        color: None,
        fill: None,
        extra: Default::default(),
    });
    let rendered = render_panel(
        &project,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    assert!(!rendered.warnings.is_empty());
    assert_ne!(rgba(&rendered).get_pixel(230, 130).0[..3], [0, 0, 0]);
}

#[test]
fn render_bold_differs_from_regular() {
    let mut regular = fixture();
    let text = Layer {
        id: "text".into(),
        layer_type: "text".into(),
        x: 100.0,
        y: 100.0,
        width: 1000.0,
        height: 300.0,
        opacity: 1.0,
        hidden: false,
        label: String::new(),
        src: None,
        fit: None,
        crop: None,
        text: Some("Bold?".into()),
        font_size: Some(120.0),
        weight: Some("regular".into()),
        align: Some("left".into()),
        color: Some("white".into()),
        fill: None,
        extra: Default::default(),
    };
    panel(&mut regular, 0).layers = vec![text.clone()];
    let mut bold = regular.clone();
    panel(&mut bold, 0).layers[0].weight = Some("bold".into());
    let regular = render_panel(
        &regular,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    let bold = render_panel(
        &bold,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    assert_ne!(regular.png, bold.png);
}

#[test]
fn render_strokes_draw() {
    let mut without = fixture();
    panel(&mut without, 0).layers.clear();
    panel(&mut without, 0).strokes.clear();
    let mut with = without.clone();
    panel(&mut with, 0).strokes.push(Stroke {
        color: "white".into(),
        width: 20.0,
        points: vec![[0.0, 0.0], [1440.0, 900.0]],
        extra: Default::default(),
    });
    let without = render_panel(
        &without,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    let with = render_panel(
        &with,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    assert_ne!(without.png, with.png);
}

#[test]
fn render_board_has_caption_strip() {
    let mut project = fixture();
    panel(&mut project, 0).direction = "Camera tracks left.".into();
    let stage = render_panel(
        &project,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    let board = render_panel(
        &project,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Board,
    )
    .unwrap();
    assert!(board.height > stage.height);
    assert_ne!(board.png, stage.png);
}

#[test]
fn render_cut_sheet_shows_each_shot() {
    let mut project = fixture();
    for (index, color) in ["red", "green", "blue", "yellow"].iter().enumerate() {
        panel(&mut project, index).background = (*color).into();
    }
    let compiled = compile_story(&project).unwrap();
    let rendered = render_cut_sheet(&project, Path::new("."), &compiled, 480).unwrap();
    let pixels = rgba(&rendered);
    let mut colors = std::collections::BTreeSet::new();
    for (_, _, pixel) in pixels.enumerate_pixels() {
        colors.insert([pixel[0], pixel[1], pixel[2]]);
    }
    assert!(colors.len() > 4, "contact sheet should retain its panels");
}

#[test]
fn render_warns_on_overflow() {
    let mut project = fixture();
    panel(&mut project, 0).layers = vec![Layer {
        id: "overflow".into(),
        layer_type: "text".into(),
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        opacity: 1.0,
        hidden: false,
        label: String::new(),
        src: None,
        fit: None,
        crop: None,
        text: Some("This text cannot fit in a ten-pixel box.".repeat(10)),
        font_size: Some(64.0),
        weight: Some("regular".into()),
        align: Some("left".into()),
        color: Some("white".into()),
        fill: None,
        extra: Default::default(),
    }];
    let rendered = render_panel(
        &project,
        Path::new("."),
        "shot-1",
        "take-1",
        "panel-1",
        240,
        RenderMode::Stage,
    )
    .unwrap();
    assert!(
        rendered
            .warnings
            .iter()
            .any(|warning| warning.field.contains("overflow"))
    );
}
