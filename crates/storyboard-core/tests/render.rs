#![cfg(feature = "render")]

use std::fs;
use std::path::Path;

use image::{ImageFormat, Rgba, RgbaImage};
use storyboard_core::{Fit, LayerKind, Project, Rect, RenderError, RenderOptions, render_frame};
use tempfile::TempDir;

const FIXTURE: &str = include_str!("fixtures/small.json");

fn fixture() -> Project {
    serde_json::from_str(FIXTURE).expect("fixture parses")
}

fn project_dir() -> TempDir {
    let temp = tempfile::tempdir().expect("temporary project directory");
    let assets = temp.path().join("assets");
    fs::create_dir(&assets).expect("assets directory");
    let image = RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]));
    image
        .save_with_format(assets.join("a.png"), ImageFormat::Png)
        .expect("write generated fixture PNG");
    temp
}

fn render(project: &Project, root: &Path) -> Vec<u8> {
    render_at_width(project, root, 480)
}

fn render_at_width(project: &Project, root: &Path, width: u32) -> Vec<u8> {
    render_frame(project, root, "a", "t1", "k1", &RenderOptions { width }).expect("render frame")
}

fn keyframe(project: &mut Project) -> &mut storyboard_core::Keyframe {
    &mut project.scenes[0].takes[0].body.keyframes[0]
}

fn image_layer(project: &mut Project) -> &mut storyboard_core::Layer {
    &mut keyframe(project).layers[2]
}

fn image_at(project: &mut Project, x: f64, y: f64, width: f64, height: f64, fit: Fit) {
    let layer = image_layer(project);
    layer.x = x;
    layer.y = y;
    layer.width = width;
    layer.height = height;
    let LayerKind::Image { fit: layer_fit, .. } = &mut layer.kind else {
        panic!("fixture image layer")
    };
    *layer_fit = fit;
}

fn hide_non_image_layers(project: &mut Project) {
    keyframe(project).layers[0].hidden = true;
    keyframe(project).layers[1].hidden = true;
}

fn at_output_scale(project: &mut Project) {
    project.format.width = 480;
    project.format.height = 300;
}

fn pixels(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes)
        .expect("PNG bytes decode")
        .to_rgba8()
}

fn set_text_layer(project: &mut Project, x: f64, y: f64, width: f64, height: f64) {
    keyframe(project).layers[0].hidden = true;
    keyframe(project).layers[2].hidden = true;
    let layer = &mut keyframe(project).layers[1];
    layer.x = x;
    layer.y = y;
    layer.width = width;
    layer.height = height;
}

fn ink_count(image: &RgbaImage) -> usize {
    image
        .pixels()
        .filter(|pixel| pixel.0 != [0x11, 0x11, 0x11, 0xff])
        .count()
}

fn assert_shifted_left(baseline: &RgbaImage, shifted: &RgbaImage, amount: u32) {
    for y in 0..shifted.height() {
        for x in 0..shifted.width() {
            let expected = if x + amount < baseline.width() {
                *baseline.get_pixel(x + amount, y)
            } else {
                Rgba([0x11, 0x11, 0x11, 0xff])
            };
            assert_eq!(*shifted.get_pixel(x, y), expected, "pixel {x},{y}");
        }
    }
}

fn assert_shifted_up(baseline: &RgbaImage, shifted: &RgbaImage, amount: u32) {
    for y in 0..shifted.height() {
        for x in 0..shifted.width() {
            let expected = if y + amount < baseline.height() {
                *baseline.get_pixel(x, y + amount)
            } else {
                Rgba([0x11, 0x11, 0x11, 0xff])
            };
            assert_eq!(*shifted.get_pixel(x, y), expected, "pixel {x},{y}");
        }
    }
}

#[test]
fn solid_pixel_matches_fill() {
    let root = project_dir();
    let image = pixels(&render(&fixture(), root.path()));
    assert_eq!(image.get_pixel(10, 10).0, [0x22, 0x22, 0x22, 0xff]);
}

#[test]
fn output_dimensions_follow_aspect() {
    let root = project_dir();
    let image = pixels(&render(&fixture(), root.path()));
    assert_eq!(image.dimensions(), (480, 300));
}

#[test]
fn canvas_above_64_megapixels_is_render_error() {
    let root = project_dir();
    let mut project = fixture();
    project.format.width = 1;
    project.format.height = 8192;
    for layer in &mut keyframe(&mut project).layers {
        layer.hidden = true;
    }

    assert!(matches!(
        render_frame(
            &project,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 8192 },
        ),
        Err(RenderError::Render(_))
    ));
}

#[test]
fn missing_image_is_error() {
    let root = project_dir();
    let mut project = fixture();
    let LayerKind::Image { src, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[2].kind
    else {
        panic!("fixture image layer")
    };
    *src = "assets/missing.png".into();
    assert!(matches!(
        render_frame(
            &project,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 480 },
        ),
        Err(RenderError::Media(_))
    ));
}

#[test]
fn hidden_layer_not_drawn() {
    let root = project_dir();
    let mut project = fixture();
    project.scenes[0].takes[0].body.keyframes[0].layers[0].hidden = true;
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(10, 10).0, [0x11, 0x11, 0x11, 0xff]);
}

#[test]
fn box_layer_has_outline() {
    let root = project_dir();
    let mut project = fixture();
    let layer = &mut project.scenes[0].takes[0].body.keyframes[0].layers[0];
    layer.x = 120.0;
    layer.y = 300.0;
    layer.width = 240.0;
    layer.height = 180.0;
    layer.kind = LayerKind::Box;
    let image = pixels(&render(&project, root.path()));
    assert!(
        (40..120).any(|x| image.get_pixel(x, 100).0 != [0x11, 0x11, 0x11, 0xff]),
        "dashed box border changes at least one top-edge pixel"
    );
}

#[test]
fn text_partly_off_canvas_is_cut_not_moved() {
    let root = project_dir();
    let mut horizontal = fixture();
    at_output_scale(&mut horizontal);
    set_text_layer(&mut horizontal, 20.0, 40.0, 300.0, 180.0);
    let LayerKind::Text {
        text, font_size, ..
    } = &mut keyframe(&mut horizontal).layers[1].kind
    else {
        panic!("text layer");
    };
    *text = "Hello".into();
    *font_size = 100.0;
    let horizontal_baseline = pixels(&render(&horizontal, root.path()));
    keyframe(&mut horizontal).layers[1].x = -60.0;
    let horizontal_shifted = pixels(&render(&horizontal, root.path()));
    assert_shifted_left(&horizontal_baseline, &horizontal_shifted, 80);
    assert!(ink_count(&horizontal_shifted) < ink_count(&horizontal_baseline));

    let mut vertical = fixture();
    at_output_scale(&mut vertical);
    set_text_layer(&mut vertical, 20.0, 40.0, 300.0, 180.0);
    let LayerKind::Text {
        text, font_size, ..
    } = &mut keyframe(&mut vertical).layers[1].kind
    else {
        panic!("text layer");
    };
    *text = "Hello".into();
    *font_size = 100.0;
    let vertical_baseline = pixels(&render(&vertical, root.path()));
    keyframe(&mut vertical).layers[1].y = -40.0;
    let vertical_shifted = pixels(&render(&vertical, root.path()));
    assert_shifted_up(&vertical_baseline, &vertical_shifted, 80);
    assert!(ink_count(&vertical_shifted) < ink_count(&vertical_baseline));
}

#[test]
fn centred_text_uses_real_rect() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    set_text_layer(&mut project, -200.0, 40.0, 500.0, 140.0);
    let LayerKind::Text {
        text,
        font_size,
        align,
        ..
    } = &mut keyframe(&mut project).layers[1].kind
    else {
        panic!("text layer");
    };
    *text = "H".into();
    *font_size = 100.0;
    *align = "center".into();
    let image = pixels(&render(&project, root.path()));
    let columns: Vec<u32> = (0..image.width())
        .filter(|&x| {
            (0..image.height()).any(|y| image.get_pixel(x, y).0 != [0x11, 0x11, 0x11, 0xff])
        })
        .collect();
    let center = (columns[0] + columns[columns.len() - 1]) as f32 / 2.0;
    assert!(
        (45.0..=55.0).contains(&center),
        "text center is {center}, expected the real rect center at 50"
    );
}

#[test]
fn box_off_canvas_has_no_false_edge() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    keyframe(&mut project).layers[1].hidden = true;
    keyframe(&mut project).layers[2].hidden = true;
    let layer = &mut keyframe(&mut project).layers[0];
    layer.x = -50.0;
    layer.y = 50.0;
    layer.width = 100.0;
    layer.height = 50.0;
    layer.label.clear();
    layer.extra.clear();
    layer.kind = LayerKind::Box;
    let image = pixels(&render(&project, root.path()));
    assert!(
        (51..100).all(|y| image.get_pixel(0, y).0 == [0x11, 0x11, 0x11, 0xff]),
        "a box's off-canvas left edge must not be moved to column zero"
    );
}

#[test]
fn text_is_antialiased() {
    let root = project_dir();
    let mut project = fixture();
    keyframe(&mut project).layers[0].hidden = true;
    let image = pixels(&render(&project, root.path()));
    assert!(
        image
            .enumerate_pixels()
            .filter(|(x, y, _)| (40..80).contains(x) && *y < 40)
            .any(|(_, _, pixel)| {
                let [red, green, blue, alpha] = pixel.0;
                alpha == 0xff && red == green && green == blue && red > 0x11 && red < 0xff
            }),
        "text pixels must include antialiased coverage"
    );
}

#[test]
fn symlink_outside_project_refused() {
    let root = project_dir();
    let outside = tempfile::tempdir().expect("external directory");
    let outside_image = outside.path().join("outside.png");
    fs::write(
        &outside_image,
        fs::read(root.path().join("assets/a.png")).expect("fixture image"),
    )
    .expect("external image");
    std::os::unix::fs::symlink(&outside_image, root.path().join("assets/escape.png"))
        .expect("fixture symlink");
    let mut project = fixture();
    let LayerKind::Image { src, .. } =
        &mut project.scenes[0].takes[0].body.keyframes[0].layers[2].kind
    else {
        panic!("fixture image layer")
    };
    *src = "assets/escape.png".into();
    assert!(matches!(
        render_frame(
            &project,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 480 },
        ),
        Err(RenderError::Media(_))
    ));
}

#[test]
fn oversized_image_is_media_error() {
    let root = project_dir();
    assert!(
        render_frame(
            &fixture(),
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 480 },
        )
        .is_ok(),
        "small control image must render"
    );
    let oversized = root.path().join("assets/oversized.png");
    fs::write(&oversized, png_header(16_385, 1)).expect("oversized PNG header");
    let mut project = fixture();
    let LayerKind::Image { src, .. } = &mut image_layer(&mut project).kind else {
        panic!("fixture image layer")
    };
    *src = "assets/oversized.png".into();
    let result = render_frame(
        &project,
        root.path(),
        "a",
        "t1",
        "k1",
        &RenderOptions { width: 480 },
    );
    assert!(matches!(&result, Err(RenderError::Media(_))));
    assert!(result.unwrap_err().to_string().contains("limit"));
}

#[test]
fn image_fit_places_pixels() {
    let root = project_dir();
    let markers = RgbaImage::from_fn(20, 10, |x, _| {
        if x < 5 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    markers
        .save(root.path().join("assets/markers.png"))
        .expect("marker PNG");

    let mut contain = fixture();
    at_output_scale(&mut contain);
    hide_non_image_layers(&mut contain);
    image_at(&mut contain, 100.0, 80.0, 60.0, 40.0, Fit::Contain);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut contain).kind else {
        panic!("image")
    };
    *src = "assets/markers.png".into();
    let contain = pixels(&render(&contain, root.path()));
    assert_eq!(contain.get_pixel(130, 85).0, [0, 0, 255, 255]);
    assert_eq!(contain.get_pixel(130, 84).0, [0x11, 0x11, 0x11, 0xff]);
    assert_eq!(contain.get_pixel(130, 115).0, [0x11, 0x11, 0x11, 0xff]);

    let mut cover = fixture();
    at_output_scale(&mut cover);
    hide_non_image_layers(&mut cover);
    image_at(&mut cover, 100.0, 80.0, 60.0, 60.0, Fit::Cover);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut cover).kind else {
        panic!("image")
    };
    *src = "assets/markers.png".into();
    let cover = pixels(&render(&cover, root.path()));
    let [red, _, blue, _] = cover.get_pixel(100, 100).0;
    assert!(
        red < blue,
        "cover must crop the marker in source columns 0-4"
    );
}

#[test]
fn render_survives_extreme_geometry() {
    let root = project_dir();
    const RENDER_WIDTH: u32 = 32;
    let values = [0.0, -500_000.0, 600.0, 1_000_000.0, 1_000_001.0, 1e39];
    for kind in ["solid", "text", "box", "image"] {
        for property in 0..4 {
            for value in values {
                let mut project = fixture();
                at_output_scale(&mut project);
                keyframe(&mut project).layers[1].hidden = true;
                keyframe(&mut project).layers[2].hidden = true;
                let layer = &mut keyframe(&mut project).layers[0];
                layer.kind = match kind {
                    "solid" => LayerKind::Solid {
                        fill: "#ffffff".into(),
                    },
                    "text" => LayerKind::Text {
                        text: "H".into(),
                        font_size: 24.0,
                        weight: "regular".into(),
                        align: "left".into(),
                        color: "#ffffff".into(),
                    },
                    "box" => LayerKind::Box,
                    "image" => fixture().scenes[0].takes[0].body.keyframes[0].layers[2]
                        .kind
                        .clone(),
                    _ => unreachable!(),
                };
                match property {
                    0 => layer.x = value,
                    1 => layer.y = value,
                    2 => layer.width = value,
                    3 => layer.height = value,
                    _ => unreachable!(),
                }
                let result = std::panic::catch_unwind(|| {
                    render_frame(
                        &project,
                        root.path(),
                        "a",
                        "t1",
                        "k1",
                        &RenderOptions {
                            width: RENDER_WIDTH,
                        },
                    )
                });
                assert!(
                    result.is_ok(),
                    "{kind} property {property}={value} panicked"
                );
                if value.abs() > 1_000_000.0 {
                    assert!(
                        matches!(result.unwrap(), Err(RenderError::Render(_))),
                        "{kind} property {property}={value} must be a render error"
                    );
                }
            }
        }
    }
    for origin in [-999_999.0, -500_000.0] {
        for text in ["j", "Ấ"] {
            let mut project = fixture();
            at_output_scale(&mut project);
            set_text_layer(&mut project, origin, origin, 1_000_000.0, 1_000_000.0);
            let LayerKind::Text {
                text: layer_text, ..
            } = &mut keyframe(&mut project).layers[1].kind
            else {
                panic!("text layer");
            };
            *layer_text = text.into();
            assert!(
                std::panic::catch_unwind(|| render_frame(
                    &project,
                    root.path(),
                    "a",
                    "t1",
                    "k1",
                    &RenderOptions {
                        width: RENDER_WIDTH,
                    },
                ))
                .expect("joint extreme geometry must not panic")
                .is_ok(),
                "joint extreme geometry must render for {text} at {origin}"
            );
        }
    }
    for font_size in [1e-3, 4096.0, 4097.0, 1e39] {
        let mut project = fixture();
        at_output_scale(&mut project);
        set_text_layer(&mut project, 0.0, 0.0, 300.0, 200.0);
        let LayerKind::Text {
            font_size: size, ..
        } = &mut keyframe(&mut project).layers[1].kind
        else {
            panic!("text layer");
        };
        *size = font_size;
        let result = render_frame(
            &project,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions {
                width: RENDER_WIDTH,
            },
        );
        if font_size <= 4096.0 {
            assert!(result.is_ok(), "font size {font_size} must render");
        } else {
            assert!(
                matches!(result, Err(RenderError::Render(_))),
                "font size {font_size} must be a render error"
            );
        }
    }
}

#[test]
fn limits_agree_at_every_width() {
    let root = project_dir();
    for kind in ["solid", "text", "box", "image-fill", "image-cover"] {
        for (property, value, should_render) in [
            ("x", -500_000.0, true),
            ("y", -500_000.0, true),
            ("width", 1_000_000.0, true),
            ("height", 1_000_000.0, true),
            ("x", 1_000_001.0, false),
            ("y", -1_000_001.0, false),
            ("width", 1_000_001.0, false),
            ("height", 1_000_001.0, false),
        ] {
            for width in [320, 960, 1440] {
                let mut project = fixture();
                project.format.height = 5;
                keyframe(&mut project).layers[1].hidden = true;
                keyframe(&mut project).layers[2].hidden = true;
                let layer = &mut keyframe(&mut project).layers[0];
                layer.x = 0.0;
                layer.y = 0.0;
                layer.width = 100.0;
                layer.height = 100.0;
                layer.kind = match kind {
                    "solid" => LayerKind::Solid {
                        fill: "#ffffff".into(),
                    },
                    "text" => LayerKind::Text {
                        text: "j".into(),
                        font_size: 24.0,
                        weight: "regular".into(),
                        align: "left".into(),
                        color: "#ffffff".into(),
                    },
                    "box" => LayerKind::Box,
                    "image-fill" | "image-cover" => {
                        let mut image = fixture().scenes[0].takes[0].body.keyframes[0].layers[2]
                            .kind
                            .clone();
                        let LayerKind::Image { fit, .. } = &mut image else {
                            unreachable!()
                        };
                        *fit = if kind == "image-fill" {
                            Fit::Fill
                        } else {
                            Fit::Cover
                        };
                        image
                    }
                    _ => unreachable!(),
                };
                match property {
                    "x" => {
                        layer.x = value;
                        if should_render {
                            layer.width = 1_000_000.0;
                        }
                    }
                    "y" => {
                        layer.y = value;
                        if should_render {
                            layer.height = 1_000_000.0;
                        }
                    }
                    "width" => layer.width = value,
                    "height" => layer.height = value,
                    _ => unreachable!(),
                }
                let result = render_frame(
                    &project,
                    root.path(),
                    "a",
                    "t1",
                    "k1",
                    &RenderOptions { width },
                );
                assert_eq!(
                    result.is_ok(),
                    should_render,
                    "{kind} {property}={value} at width {width}: {result:?}"
                );
                if !should_render {
                    assert!(matches!(result, Err(RenderError::Render(_))));
                }
            }
        }
    }
    for (kind, fit) in [("image-fill", Fit::Fill), ("image-cover", Fit::Cover)] {
        for width in [320, 960, 1440] {
            let mut project = fixture();
            project.format.height = 5;
            hide_non_image_layers(&mut project);
            image_at(
                &mut project,
                -500_000.0,
                -500_000.0,
                1_000_000.0,
                1_000_000.0,
                fit.clone(),
            );
            let result = render_frame(
                &project,
                root.path(),
                "a",
                "t1",
                "k1",
                &RenderOptions { width },
            );
            assert!(
                result.is_ok(),
                "{kind} joint in-limit geometry at width {width}: {result:?}"
            );
        }
    }
    for font_size in [4096.0, 4097.0] {
        for width in [320, 960, 1440] {
            let mut project = fixture();
            project.format.height = 5;
            set_text_layer(&mut project, 0.0, 0.0, 100.0, 100.0);
            let LayerKind::Text {
                font_size: layer_size,
                ..
            } = &mut keyframe(&mut project).layers[1].kind
            else {
                panic!("text layer");
            };
            *layer_size = font_size;
            let result = render_frame(
                &project,
                root.path(),
                "a",
                "t1",
                "k1",
                &RenderOptions { width },
            );
            assert_eq!(
                result.is_ok(),
                font_size <= 4096.0,
                "font size {font_size} at width {width}: {result:?}"
            );
            if font_size > 4096.0 {
                assert!(matches!(result, Err(RenderError::Render(_))));
            }
        }
    }
}

#[test]
fn thin_image_layers_render_at_every_width() {
    let root = project_dir();
    for (x, y, layer_width, layer_height) in [
        (600.0, 100.0, 1e-5, 100.0),
        (600.0, 100.0, 100.0, 1e-6),
        (1000.0, 800.0, 1e-5, 1e-5),
        (1439.99999, 0.0, 1.0, 100.0),
    ] {
        for width in [320, 960, 1440] {
            let mut project = fixture();
            hide_non_image_layers(&mut project);
            image_at(&mut project, x, y, layer_width, layer_height, Fit::Fill);
            let result = render_frame(
                &project,
                root.path(),
                "a",
                "t1",
                "k1",
                &RenderOptions { width },
            );
            assert!(
                result.is_ok(),
                "thin image ({x}, {y}, {layer_width}, {layer_height}) at width {width}: {result:?}"
            );
        }
    }
}

#[test]
fn text_negative_fractional_origin_shifts_exactly() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    set_text_layer(&mut project, 20.5, 40.0, 300.0, 180.0);
    let LayerKind::Text {
        text, font_size, ..
    } = &mut keyframe(&mut project).layers[1].kind
    else {
        panic!("text layer");
    };
    *text = "Hello".into();
    *font_size = 100.0;
    let baseline = pixels(&render(&project, root.path()));
    keyframe(&mut project).layers[1].x = -59.5;
    let shifted = pixels(&render(&project, root.path()));
    assert_shifted_left(&baseline, &shifted, 80);
}

#[test]
fn huge_negative_origin_with_descender_does_not_panic() {
    let root = project_dir();
    for text in ["j", "Ấ"] {
        let mut project = fixture();
        set_text_layer(&mut project, -500_000.0, 0.0, 1_000_000.0, 1_000_000.0);
        let LayerKind::Text {
            text: layer_text, ..
        } = &mut keyframe(&mut project).layers[1].kind
        else {
            panic!("text layer");
        };
        *layer_text = text.into();
        let result = std::panic::catch_unwind(|| {
            render_frame(
                &project,
                root.path(),
                "a",
                "t1",
                "k1",
                &RenderOptions { width: 1440 },
            )
        });
        assert!(result.is_ok(), "{text} panicked");
        assert!(result.unwrap().is_ok(), "{text} did not render");
    }
}

#[test]
fn box_spanning_canvas_keeps_visible_right_edge() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    keyframe(&mut project).layers[1].hidden = true;
    keyframe(&mut project).layers[2].hidden = true;
    let layer = &mut keyframe(&mut project).layers[0];
    layer.x = -50.0;
    layer.y = 50.0;
    layer.width = 51.0;
    layer.height = 50.0;
    layer.label.clear();
    layer.extra.clear();
    layer.kind = LayerKind::Box;
    let image = pixels(&render(&project, root.path()));
    assert!(
        (51..99).any(|y| { (0..=2).any(|x| image.get_pixel(x, y).0 != [0x11, 0x11, 0x11, 0xff]) }),
        "the visible right edge at x=1 must remain"
    );
}

#[test]
fn huge_box_keeps_top_edge_at_every_width() {
    let root = project_dir();
    for width in [320, 960] {
        let mut project = fixture();
        keyframe(&mut project).layers[1].hidden = true;
        keyframe(&mut project).layers[2].hidden = true;
        let layer = &mut keyframe(&mut project).layers[0];
        layer.x = 10.0;
        layer.y = 10.0;
        layer.width = 1_000_000.0;
        layer.height = 100.0;
        layer.label.clear();
        layer.extra.clear();
        layer.kind = LayerKind::Box;
        let image = pixels(&render_at_width(&project, root.path(), width));
        assert!(
            (0..12).any(|y| {
                (10..image.width()).any(|x| image.get_pixel(x, y).0 != [0x11, 0x11, 0x11, 0xff])
            }),
            "top edge missing at width {width}"
        );
    }
}

#[test]
fn on_canvas_box_keeps_full_stroke_width() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    keyframe(&mut project).layers[1].hidden = true;
    keyframe(&mut project).layers[2].hidden = true;
    let layer = &mut keyframe(&mut project).layers[0];
    layer.x = 10.0;
    layer.y = 10.0;
    layer.width = 100.0;
    layer.height = 100.0;
    layer.label.clear();
    layer.extra.clear();
    layer.kind = LayerKind::Box;
    let image = pixels(&render(&project, root.path()));
    assert_ne!(image.get_pixel(12, 9).0, [0x11, 0x11, 0x11, 0xff]);
    assert_ne!(image.get_pixel(12, 10).0, [0x11, 0x11, 0x11, 0xff]);
}

#[test]
fn text_uses_bundled_font() {
    let root = project_dir();
    let mut latin = fixture();
    at_output_scale(&mut latin);
    set_text_layer(&mut latin, 100.0, 0.0, 300.0, 140.0);
    let LayerKind::Text {
        text, font_size, ..
    } = &mut keyframe(&mut latin).layers[1].kind
    else {
        panic!("text")
    };
    *text = "HH".into();
    *font_size = 100.0;
    let image = pixels(&render(&latin, root.path()));
    let stems = (0..image.height())
        .map(|y| {
            let mut groups = Vec::new();
            let mut start = None;
            for x in 0..image.width() {
                let ink = image.get_pixel(x, y).0 != [0x11, 0x11, 0x11, 0xff];
                match (start, ink) {
                    (None, true) => start = Some(x),
                    (Some(left), false) => {
                        groups.push((left, x - 1));
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(left) = start {
                groups.push((left, image.width() - 1));
            }
            groups
        })
        .find(|groups| groups.len() == 4)
        .expect("a production-rendered HH row with four stems");
    let advance = stems[2].0 - stems[0].0;
    assert!(
        (72..=76).contains(&advance),
        "production Noto H stem spacing: {advance}"
    );

    let mut missing = fixture();
    at_output_scale(&mut missing);
    keyframe(&mut missing).layers[0].hidden = true;
    if let LayerKind::Text {
        text, font_size, ..
    } = &mut keyframe(&mut missing).layers[1].kind
    {
        *font_size = 100.0;
        *text = "漢".into();
    } else {
        panic!("text");
    }
    let han = render(&missing, root.path());
    if let LayerKind::Text { text, .. } = &mut keyframe(&mut missing).layers[1].kind {
        *text = "字".into();
    }
    assert_eq!(
        han,
        render(&missing, root.path()),
        "missing glyphs must not fall back"
    );
}

#[test]
fn transparent_png_blends() {
    let root = project_dir();
    let source = RgbaImage::from_fn(2, 1, |x, _| Rgba([255, 0, 0, if x == 0 { 0 } else { 128 }]));
    source
        .save(root.path().join("assets/alpha.png"))
        .expect("alpha PNG");
    let mut project = fixture();
    at_output_scale(&mut project);
    hide_non_image_layers(&mut project);
    image_at(&mut project, 0.0, 0.0, 2.0, 1.0, Fit::Fill);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut project).kind else {
        panic!("image")
    };
    *src = "assets/alpha.png".into();
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(0, 0).0, [0x11, 0x11, 0x11, 0xff]);
    let [red, green, blue, alpha] = image.get_pixel(1, 0).0;
    assert!(
        (134..=138).contains(&red)
            && (7..=9).contains(&green)
            && (7..=9).contains(&blue)
            && alpha == 255
    );
}

#[test]
fn colors_accept_short_hex_and_css_names() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    keyframe(&mut project).layers[1].hidden = true;
    keyframe(&mut project).layers[0].kind = LayerKind::Solid {
        fill: "#fff".into(),
    };
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(10, 10).0, [255, 255, 255, 255]);
    keyframe(&mut project).layers[0].kind = LayerKind::Solid { fill: "red".into() };
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(10, 10).0, [255, 0, 0, 255]);
}

#[test]
fn invalid_color_and_overflow_rect_are_errors() {
    let root = project_dir();
    let mut color = fixture();
    at_output_scale(&mut color);
    keyframe(&mut color).layers[0].kind = LayerKind::Solid {
        fill: "#aébbb".into(),
    };
    assert!(
        std::panic::catch_unwind(|| render_frame(
            &color,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 480 }
        ))
        .expect("invalid color must not panic")
        .is_err()
    );
    let mut geometry = fixture();
    at_output_scale(&mut geometry);
    keyframe(&mut geometry).layers[0].width = 1e39;
    assert!(
        std::panic::catch_unwind(|| render_frame(
            &geometry,
            root.path(),
            "a",
            "t1",
            "k1",
            &RenderOptions { width: 480 }
        ))
        .expect("overflowing rect must not panic")
        .is_err()
    );
}

#[test]
fn crop_is_applied() {
    let root = project_dir();
    let stripes = RgbaImage::from_fn(20, 10, |x, _| {
        if x < 10 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    stripes
        .save(root.path().join("assets/crop.png"))
        .expect("crop image");
    let mut project = fixture();
    at_output_scale(&mut project);
    hide_non_image_layers(&mut project);
    image_at(&mut project, 0.0, 0.0, 40.0, 20.0, Fit::Fill);
    let LayerKind::Image { src, crop, .. } = &mut image_layer(&mut project).kind else {
        panic!("image")
    };
    *src = "assets/crop.png".into();
    *crop = Some(Rect {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
    });
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(30, 10).0, [255, 0, 0, 255]);
}

#[test]
fn box_uses_label_before_extra_type() {
    let root = project_dir();
    let mut label = fixture();
    at_output_scale(&mut label);
    let layer = &mut keyframe(&mut label).layers[0];
    layer.kind = LayerKind::Box;
    layer.label = "L".into();
    layer
        .extra
        .insert("type".into(), serde_json::Value::String("T".into()));
    let mut type_only = label.clone();
    type_only.scenes[0].takes[0].body.keyframes[0].layers[0].label = "T".into();
    assert_ne!(render(&label, root.path()), render(&type_only, root.path()));
}

#[test]
fn box_empty_label_falls_back_to_extra_type() {
    let root = project_dir();
    let mut fallback = fixture();
    at_output_scale(&mut fallback);
    let layer = &mut keyframe(&mut fallback).layers[0];
    layer.kind = LayerKind::Box;
    layer.label.clear();
    layer
        .extra
        .insert("type".into(), serde_json::Value::String("Fallback".into()));
    let mut explicit = fallback.clone();
    explicit.scenes[0].takes[0].body.keyframes[0].layers[0].label = "Fallback".into();
    assert_eq!(
        render(&fallback, root.path()),
        render(&explicit, root.path())
    );
}

#[test]
fn svg_text_draws() {
    let root = project_dir();
    fs::write(root.path().join("assets/text.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><text x="0" y="16" font-family="Noto Sans" font-size="20" fill="red">H</text></svg>"#).expect("SVG");
    let mut project = fixture();
    at_output_scale(&mut project);
    hide_non_image_layers(&mut project);
    image_at(&mut project, 0.0, 0.0, 40.0, 20.0, Fit::Fill);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut project).kind else {
        panic!("image")
    };
    *src = "assets/text.svg".into();
    let image = pixels(&render(&project, root.path()));
    assert!(
        image
            .pixels()
            .any(|pixel| pixel.0[0] > 0x80 && pixel.0[1] < 0x11)
    );
}

#[test]
fn resized_image_reuses_cache() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    image_at(&mut project, 50.0, 40.0, 80.0, 40.0, Fit::Fill);
    render(&project, root.path());
    let cache = root.path().join(".cache").join("images");
    let entry = fs::read_dir(&cache)
        .expect("resized cache exists")
        .next()
        .expect("cached resize")
        .expect("entry")
        .path();
    let modified = fs::metadata(&entry)
        .expect("cache metadata")
        .modified()
        .expect("mtime");
    render(&project, root.path());
    assert_eq!(
        fs::metadata(entry)
            .expect("cache metadata")
            .modified()
            .expect("mtime"),
        modified
    );
}

#[test]
fn corrupt_resized_cache_is_a_miss() {
    let root = project_dir();
    let mut project = fixture();
    at_output_scale(&mut project);
    image_at(&mut project, 50.0, 40.0, 80.0, 40.0, Fit::Fill);
    let expected = render(&project, root.path());
    let cache = root.path().join(".cache").join("images");
    let entry = fs::read_dir(&cache)
        .expect("resized cache exists")
        .next()
        .expect("cached resize")
        .expect("entry")
        .path();
    fs::write(&entry, "not an image").expect("corrupt resized cache");
    assert_eq!(render(&project, root.path()), expected);
}

#[test]
fn svg_href_outside_project_refused() {
    let root = project_dir();
    let outside = tempfile::tempdir().expect("outside");
    RgbaImage::from_pixel(10, 10, Rgba([255, 0, 0, 255]))
        .save(outside.path().join("red.png"))
        .expect("outside image");
    fs::write(root.path().join("assets/outside.svg"), format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="{}"/></svg>"#, outside.path().join("red.png").display())).expect("SVG");
    let mut project = fixture();
    at_output_scale(&mut project);
    hide_non_image_layers(&mut project);
    image_at(&mut project, 0.0, 0.0, 10.0, 10.0, Fit::Fill);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut project).kind else {
        panic!("image")
    };
    *src = "assets/outside.svg".into();
    let image = pixels(&render(&project, root.path()));
    assert_eq!(image.get_pixel(1, 1).0, [0x11, 0x11, 0x11, 0xff]);
}

#[test]
fn svg_output_is_limited() {
    let root = project_dir();
    fs::write(
        root.path().join("assets/large.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16384" height="4097"/>"#,
    )
    .expect("SVG");
    let mut project = fixture();
    at_output_scale(&mut project);
    let LayerKind::Image { src, .. } = &mut image_layer(&mut project).kind else {
        panic!("image")
    };
    *src = "assets/large.svg".into();
    assert!(
        matches!(render_frame(&project, root.path(), "a", "t1", "k1", &RenderOptions { width: 480 }), Err(RenderError::Media(message)) if message.contains("limit"))
    );
}

fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut header = vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13];
    header.extend_from_slice(b"IHDR");
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    header.extend_from_slice(&crc32(&header[12..]).to_be_bytes());
    header
}

fn crc32(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0xffff_ffff, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |value, _| {
            if value & 1 == 1 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            }
        })
    }) ^ 0xffff_ffff
}
