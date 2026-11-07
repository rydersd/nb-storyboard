//! Deterministic panel and sequence rendering using the bundled Noto Sans font.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use cosmic_text::{
    Align, Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache,
    Weight, fontdb,
};
use image::ImageReader;
use thiserror::Error;
use tiny_skia::{
    Color, IntSize, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke as SkiaStroke,
    Transform,
};

use crate::{Compiled, Layer, Panel, Project, Shot, Take, parse_color};

const MAX_CANVAS_PIXELS: u64 = 64_000_000;
const FONT: &[u8] = include_bytes!("NotoSans-Variable.ttf");
const _: &[u8] = include_bytes!("OFL.txt");

/// The stage is the panel image; board adds its contextual caption beneath it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Stage,
    Board,
}

/// A non-fatal rendering condition. The PNG is still usable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub field: String,
    pub message: String,
}

/// A deterministic PNG result, including its actual output dimensions and non-fatal warnings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("output width must be between 1 and 8192")]
    Width,
    #[error("render canvas exceeds 64 megapixels")]
    Canvas,
    #[error("unknown shot {0}")]
    Shot(String),
    #[error("unknown take {take} for shot {shot}")]
    Take { shot: String, take: String },
    #[error("unknown panel {panel} for {shot}/{take}")]
    Panel {
        shot: String,
        take: String,
        panel: String,
    },
    #[error("could not encode PNG: {0}")]
    Encode(String),
}

/// Renders a selected panel. Source failures and unsupported layer values become warnings.
pub fn render_panel(
    project: &Project,
    project_root: &Path,
    shot_id: &str,
    take_id: &str,
    panel_id: &str,
    width: u32,
    mode: RenderMode,
) -> Result<Rendered, RenderError> {
    let (_, shot, take, panel) = find_panel(project, shot_id, take_id, panel_id)?;
    let (pixmap, warnings) = render_one(
        project,
        project_root,
        PanelContext {
            shot,
            take,
            panel,
            number: shot_number(project, shot_id),
        },
        width,
        mode,
    )?;
    encoded(pixmap, warnings)
}

/// Renders one tile for every compiled sequence item in playback order.
pub fn render_cut_sheet(
    project: &Project,
    project_root: &Path,
    sequence: &Compiled,
    width: u32,
) -> Result<Rendered, RenderError> {
    check_width(width)?;
    let count = sequence.items.len().max(1);
    let columns = count.min(3) as u32;
    let tile_width = (width / columns).max(1);
    let tile_height = stage_height(project, tile_width)?;
    let rows = u32::try_from(count.div_ceil(columns as usize)).map_err(|_| RenderError::Canvas)?;
    let height = tile_height.checked_mul(rows).ok_or(RenderError::Canvas)?;
    check_canvas(width, height)?;
    let mut sheet = Pixmap::new(width, height).ok_or(RenderError::Canvas)?;
    sheet.fill(Color::from_rgba8(232, 229, 222, 255));
    let mut warnings = Vec::new();
    for (index, item) in sequence.items.iter().enumerate() {
        let Some((_, shot, take)) = find_take(project, &item.shot, &item.take) else {
            warnings.push(Warning {
                field: format!("sequence.items[{index}]"),
                message: "compiled shot or take is no longer present".into(),
            });
            continue;
        };
        let offset_seconds = item.offset as f64 / f64::from(project.fps.max(1));
        let Some(panel) = take
            .panels
            .iter()
            .rev()
            .find(|panel| panel.time <= offset_seconds)
        else {
            warnings.push(Warning {
                field: format!("sequence.items[{index}]"),
                message: "take has no panel at this time".into(),
            });
            continue;
        };
        let (tile, tile_warnings) = render_one(
            project,
            project_root,
            PanelContext {
                shot,
                take,
                panel,
                number: shot_number(project, &shot.id),
            },
            tile_width,
            RenderMode::Stage,
        )?;
        warnings.extend(tile_warnings.into_iter().map(|mut warning| {
            warning.field = format!("sequence.items[{index}].{}", warning.field);
            warning
        }));
        let column = u32::try_from(index).map_err(|_| RenderError::Canvas)? % columns;
        let row = u32::try_from(index).map_err(|_| RenderError::Canvas)? / columns;
        sheet.draw_pixmap(
            i32::try_from(column * tile_width).map_err(|_| RenderError::Canvas)?,
            i32::try_from(row * tile_height).map_err(|_| RenderError::Canvas)?,
            tile.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    encoded(sheet, warnings)
}

fn encoded(pixmap: Pixmap, warnings: Vec<Warning>) -> Result<Rendered, RenderError> {
    let (width, height) = (pixmap.width(), pixmap.height());
    Ok(Rendered {
        png: pixmap
            .encode_png()
            .map_err(|error| RenderError::Encode(error.to_string()))?,
        width,
        height,
        warnings,
    })
}

fn find_panel<'a>(
    project: &'a Project,
    shot_id: &str,
    take_id: &str,
    panel_id: &str,
) -> Result<(&'a crate::Scene, &'a Shot, &'a Take, &'a Panel), RenderError> {
    let Some((scene, shot)) = project.scenes.iter().find_map(|scene| {
        scene
            .shots
            .iter()
            .find(|shot| shot.id == shot_id)
            .map(|shot| (scene, shot))
    }) else {
        return Err(RenderError::Shot(shot_id.into()));
    };
    let take = shot
        .takes
        .iter()
        .find(|take| take.id == take_id)
        .ok_or_else(|| RenderError::Take {
            shot: shot_id.into(),
            take: take_id.into(),
        })?;
    let panel = take
        .panels
        .iter()
        .find(|panel| panel.id == panel_id)
        .ok_or_else(|| RenderError::Panel {
            shot: shot_id.into(),
            take: take_id.into(),
            panel: panel_id.into(),
        })?;
    Ok((scene, shot, take, panel))
}

fn find_take<'a>(
    project: &'a Project,
    shot_id: &str,
    take_id: &str,
) -> Option<(&'a crate::Scene, &'a Shot, &'a Take)> {
    project.scenes.iter().find_map(|scene| {
        scene
            .shots
            .iter()
            .find(|shot| shot.id == shot_id)
            .and_then(|shot| {
                shot.takes
                    .iter()
                    .find(|take| take.id == take_id)
                    .map(|take| (scene, shot, take))
            })
    })
}

fn shot_number(project: &Project, shot_id: &str) -> usize {
    project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .position(|shot| shot.id == shot_id)
        .map_or(0, |index| index + 1)
}

struct PanelContext<'a> {
    shot: &'a Shot,
    take: &'a Take,
    panel: &'a Panel,
    number: usize,
}

fn render_one(
    project: &Project,
    root: &Path,
    context: PanelContext<'_>,
    width: u32,
    mode: RenderMode,
) -> Result<(Pixmap, Vec<Warning>), RenderError> {
    check_width(width)?;
    let image_height = stage_height(project, width)?;
    let caption_height = if mode == RenderMode::Board {
        (width / 5).clamp(48, 240)
    } else {
        0
    };
    let height = image_height
        .checked_add(caption_height)
        .ok_or(RenderError::Canvas)?;
    check_canvas(width, height)?;
    let mut pixmap = Pixmap::new(width, height).ok_or(RenderError::Canvas)?;
    let mut warnings = Vec::new();
    pixmap.fill(color_or_default(
        &context.panel.background,
        "panel.background",
        &mut warnings,
        Color::from_rgba8(245, 241, 232, 255),
    ));
    let scale = width as f32 / project.format.width.max(1) as f32;
    if context.panel.layers.is_empty() && context.panel.strokes.is_empty() {
        empty_placeholder(&mut pixmap, width, image_height);
    }
    for (index, layer) in context.panel.layers.iter().enumerate() {
        if !layer.hidden {
            draw_layer(
                &mut pixmap,
                root,
                layer,
                scale,
                image_height,
                index,
                &mut warnings,
            );
        }
    }
    draw_strokes(&mut pixmap, context.panel, scale, &mut warnings);
    if caption_height > 0 {
        draw_caption(
            &mut pixmap,
            context,
            image_height,
            caption_height,
            width,
            scale,
            &mut warnings,
        );
    }
    Ok((pixmap, warnings))
}

fn check_width(width: u32) -> Result<(), RenderError> {
    if !(1..=8192).contains(&width) {
        Err(RenderError::Width)
    } else {
        Ok(())
    }
}
fn stage_height(project: &Project, width: u32) -> Result<u32, RenderError> {
    let height = u64::from(width)
        .checked_mul(u64::from(project.format.height.max(1)))
        .ok_or(RenderError::Canvas)?
        / u64::from(project.format.width.max(1));
    u32::try_from(height.max(1)).map_err(|_| RenderError::Canvas)
}
fn check_canvas(width: u32, height: u32) -> Result<(), RenderError> {
    if u64::from(width) * u64::from(height) > MAX_CANVAS_PIXELS {
        Err(RenderError::Canvas)
    } else {
        Ok(())
    }
}

fn color_or_default(
    value: &str,
    field: &str,
    warnings: &mut Vec<Warning>,
    default: Color,
) -> Color {
    if value.is_empty() {
        return default;
    }
    match parse_color(value) {
        Some(color) => Color::from_rgba8(color.red, color.green, color.blue, color.alpha),
        None => {
            warnings.push(Warning {
                field: field.into(),
                message: format!("unsupported CSS color {value:?}"),
            });
            default
        }
    }
}
fn opacity(color: Color, value: f64) -> Color {
    Color::from_rgba(
        color.red(),
        color.green(),
        color.blue(),
        (color.alpha() * value.clamp(0.0, 1.0) as f32).clamp(0.0, 1.0),
    )
    .unwrap_or(color)
}
fn rect(layer: &Layer, scale: f32, image_height: u32) -> Option<Rect> {
    let (x, y, width, height) = (
        layer.x as f32 * scale,
        layer.y as f32 * scale,
        layer.width as f32 * scale,
        layer.height as f32 * scale,
    );
    if ![x, y, width, height].into_iter().all(f32::is_finite)
        || width <= 0.0
        || height <= 0.0
        || y >= image_height as f32
    {
        None
    } else {
        Rect::from_xywh(x, y, width, height)
    }
}

fn draw_layer(
    pixmap: &mut Pixmap,
    root: &Path,
    layer: &Layer,
    scale: f32,
    image_height: u32,
    index: usize,
    warnings: &mut Vec<Warning>,
) {
    let field = format!("layers[{index}]");
    let Some(rect) = rect(layer, scale, image_height) else {
        warnings.push(Warning {
            field,
            message: "unsupported or off-canvas layer geometry".into(),
        });
        return;
    };
    match layer.layer_type.as_str() {
        "solid" => fill_rect(
            pixmap,
            rect,
            opacity(
                color_or_default(
                    layer.fill.as_deref().unwrap_or(""),
                    &format!("{field}.fill"),
                    warnings,
                    Color::from_rgba8(180, 180, 180, 255),
                ),
                layer.opacity,
            ),
        ),
        "box" => draw_box(pixmap, rect, layer, scale),
        "text" => {
            let text = layer.text.as_deref().unwrap_or("");
            let size = layer.font_size.unwrap_or(32.0) as f32 * scale;
            if !size.is_finite() || size <= 0.0 {
                warnings.push(Warning {
                    field,
                    message: "unsupported font size".into(),
                });
                return;
            }
            let color = color_or_default(
                layer.color.as_deref().unwrap_or("black"),
                &format!("{field}.color"),
                warnings,
                Color::from_rgba8(0, 0, 0, 255),
            );
            if text_overflows(text, rect.width(), rect.height(), size) {
                warnings.push(Warning {
                    field: format!("{field}.overflow"),
                    message: "text overflows its layer bounds".into(),
                });
            }
            draw_text(
                pixmap,
                text,
                rect.x(),
                rect.y(),
                rect.width(),
                rect.height(),
                size,
                layer.align.as_deref().unwrap_or("left"),
                layer.weight.as_deref().unwrap_or("regular") == "bold",
                rgba(color, layer.opacity),
            );
        }
        "image" => draw_image(pixmap, root, layer, rect, &field, warnings),
        other => warnings.push(Warning {
            field,
            message: format!("unsupported layer type {other:?}"),
        }),
    }
}
fn fill_rect(pixmap: &mut Pixmap, rect: Rect, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
}
fn draw_box(pixmap: &mut Pixmap, rect: Rect, layer: &Layer, scale: f32) {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(80, 80, 80, 255));
    let stroke = SkiaStroke {
        width: (2.0 * scale).max(0.5),
        ..SkiaStroke::default()
    };
    stroke_rectangle(pixmap, rect, &paint, &stroke);
    if !layer.label.is_empty() {
        draw_text(
            pixmap,
            &layer.label,
            rect.x() + 4.0,
            rect.y() + 4.0,
            rect.width() - 8.0,
            rect.height() - 8.0,
            (14.0 * scale).max(8.0),
            "left",
            false,
            [80, 80, 80, 255],
        );
    }
}

fn draw_image(
    pixmap: &mut Pixmap,
    root: &Path,
    layer: &Layer,
    rect: Rect,
    field: &str,
    warnings: &mut Vec<Warning>,
) {
    let Some(src) = layer.src.as_deref() else {
        warning_box(pixmap, rect, layer, "missing image source");
        warnings.push(Warning {
            field: field.into(),
            message: "image layer has no source".into(),
        });
        return;
    };
    let Ok(source) =
        contained_file(root, src).and_then(|path| load_image(&path, layer.crop.as_ref()))
    else {
        warning_box(pixmap, rect, layer, &format!("missing: {src}"));
        warnings.push(Warning {
            field: format!("{field}.src"),
            message: format!("could not decode source {src:?}"),
        });
        return;
    };
    let (source_width, source_height) = (source.width() as f32, source.height() as f32);
    let fit = layer.fit.as_deref().unwrap_or("contain");
    let scale = match fit {
        "contain" => (rect.width() / source_width).min(rect.height() / source_height),
        "cover" => (rect.width() / source_width).max(rect.height() / source_height),
        "fill" => 0.0,
        other => {
            warnings.push(Warning {
                field: format!("{field}.fit"),
                message: format!("unsupported image fit {other:?}; using contain"),
            });
            (rect.width() / source_width).min(rect.height() / source_height)
        }
    };
    let (draw_width, draw_height) = if fit == "fill" {
        (rect.width(), rect.height())
    } else {
        (source_width * scale, source_height * scale)
    };
    let (x, y) = (
        rect.x() + (rect.width() - draw_width) / 2.0,
        rect.y() + (rect.height() - draw_height) / 2.0,
    );
    let mask = layer_mask(pixmap.width(), pixmap.height(), rect);
    pixmap.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &PixmapPaint {
            opacity: layer.opacity.clamp(0.0, 1.0) as f32,
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_row(
            draw_width / source_width,
            0.0,
            0.0,
            draw_height / source_height,
            x,
            y,
        ),
        mask.as_ref(),
    );
}

fn layer_mask(width: u32, height: u32, rect: Rect) -> Option<Mask> {
    let (width_usize, height_usize) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let mut data = vec![0; width_usize.checked_mul(height_usize)?];
    let left = rect.x().floor().max(0.0) as usize;
    let top = rect.y().floor().max(0.0) as usize;
    let right = (rect.x() + rect.width()).ceil().min(width as f32) as usize;
    let bottom = (rect.y() + rect.height()).ceil().min(height as f32) as usize;
    for row in top..bottom {
        let start = row.checked_mul(width_usize)?.checked_add(left)?;
        let end = row.checked_mul(width_usize)?.checked_add(right)?;
        data.get_mut(start..end)?.fill(255);
    }
    Mask::from_vec(data, IntSize::from_wh(width, height)?)
}
fn contained_file(root: &Path, src: &str) -> Result<PathBuf, ()> {
    if Path::new(src).is_absolute() {
        return Err(());
    }
    let root = root.canonicalize().map_err(|_| ())?;
    let path = root.join(src).canonicalize().map_err(|_| ())?;
    path.starts_with(root).then_some(path).ok_or(())
}
fn load_image(path: &Path, crop: Option<&crate::Crop>) -> Result<Pixmap, ()> {
    let image = ImageReader::open(path)
        .map_err(|_| ())?
        .with_guessed_format()
        .map_err(|_| ())?
        .decode()
        .map_err(|_| ())?;
    let image = match crop {
        None => image,
        Some(crop) => {
            if ![crop.x, crop.y, crop.width, crop.height]
                .into_iter()
                .all(f64::is_finite)
                || crop.width <= 0.0
                || crop.height <= 0.0
            {
                return Err(());
            }
            let left = crop.x.max(0.0).floor() as u32;
            let top = crop.y.max(0.0).floor() as u32;
            if left >= image.width() || top >= image.height() {
                return Err(());
            }
            let width = crop.width.ceil() as u32;
            let height = crop.height.ceil() as u32;
            image.crop_imm(
                left,
                top,
                width.min(image.width() - left),
                height.min(image.height() - top),
            )
        }
    }
    .into_rgba8();
    let (width, height) = image.dimensions();
    Pixmap::from_vec(
        image.into_raw(),
        tiny_skia::IntSize::from_wh(width, height).ok_or(())?,
    )
    .ok_or(())
}
fn warning_box(pixmap: &mut Pixmap, rect: Rect, layer: &Layer, label: &str) {
    fill_rect(pixmap, rect, Color::from_rgba8(255, 238, 210, 255));
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(170, 60, 25, 255));
    let stroke = SkiaStroke {
        width: 2.0,
        ..SkiaStroke::default()
    };
    stroke_rectangle(pixmap, rect, &paint, &stroke);
    let text = if layer.label.is_empty() {
        label
    } else {
        &layer.label
    };
    draw_text(
        pixmap,
        text,
        rect.x() + 4.0,
        rect.y() + 4.0,
        rect.width() - 8.0,
        rect.height() - 8.0,
        14.0,
        "left",
        false,
        [120, 35, 15, 255],
    );
}

fn draw_strokes(pixmap: &mut Pixmap, panel: &Panel, scale: f32, warnings: &mut Vec<Warning>) {
    for (index, stroke) in panel.strokes.iter().enumerate() {
        if stroke.points.len() < 2 {
            warnings.push(Warning {
                field: format!("strokes[{index}]"),
                message: "stroke needs at least two points".into(),
            });
            continue;
        }
        let mut builder = PathBuilder::new();
        let first = stroke.points[0];
        builder.move_to(first[0] as f32 * scale, first[1] as f32 * scale);
        for point in &stroke.points[1..] {
            builder.line_to(point[0] as f32 * scale, point[1] as f32 * scale);
        }
        let Some(path) = builder.finish() else {
            warnings.push(Warning {
                field: format!("strokes[{index}]"),
                message: "unsupported stroke points".into(),
            });
            continue;
        };
        let mut paint = Paint::default();
        paint.set_color(color_or_default(
            &stroke.color,
            &format!("strokes[{index}].color"),
            warnings,
            Color::from_rgba8(0, 0, 0, 255),
        ));
        let style = SkiaStroke {
            width: (stroke.width as f32 * scale).max(0.5),
            ..SkiaStroke::default()
        };
        if !style.width.is_finite() {
            warnings.push(Warning {
                field: format!("strokes[{index}].width"),
                message: "unsupported stroke width".into(),
            });
            continue;
        }
        pixmap.stroke_path(&path, &paint, &style, Transform::identity(), None);
    }
}
fn empty_placeholder(pixmap: &mut Pixmap, width: u32, height: u32) {
    let rect = Rect::from_xywh(
        0.5,
        0.5,
        width.saturating_sub(1) as f32,
        height.saturating_sub(1) as f32,
    )
    .expect("positive canvas");
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(130, 125, 115, 255));
    let stroke = SkiaStroke {
        width: 1.0,
        ..SkiaStroke::default()
    };
    stroke_rectangle(pixmap, rect, &paint, &stroke);
    let mut path = PathBuilder::new();
    path.move_to(0.0, 0.0);
    path.line_to(width as f32, height as f32);
    path.move_to(width as f32, 0.0);
    path.line_to(0.0, height as f32);
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}
fn stroke_rectangle(pixmap: &mut Pixmap, rect: Rect, paint: &Paint, stroke: &SkiaStroke) {
    let path = PathBuilder::from_rect(rect);
    pixmap.stroke_path(&path, paint, stroke, Transform::identity(), None);
}
fn draw_caption(
    pixmap: &mut Pixmap,
    context: PanelContext<'_>,
    image_height: u32,
    caption_height: u32,
    width: u32,
    scale: f32,
    warnings: &mut Vec<Warning>,
) {
    fill_rect(
        pixmap,
        Rect::from_xywh(
            0.0,
            image_height as f32,
            width as f32,
            caption_height as f32,
        )
        .expect("caption has size"),
        Color::from_rgba8(250, 248, 242, 255),
    );
    let mut text = format!(
        "{}  {}  {:.3}s",
        context.number, context.shot.action, context.panel.time
    );
    if !context.shot.dialogue.is_empty() {
        text.push_str(&format!("\n{}", context.shot.dialogue));
    }
    if !context.panel.direction.is_empty() {
        text.push_str(&format!("\n{}", context.panel.direction));
    }
    if !context.take.name.is_empty() {
        text.push_str(&format!("  [{}]", context.take.name));
    }
    let size = (22.0 * scale).clamp(10.0, 32.0);
    if text_overflows(
        &text,
        width as f32 - 12.0,
        caption_height as f32 - 8.0,
        size,
    ) {
        warnings.push(Warning {
            field: "caption.overflow".into(),
            message: "caption text overflows its strip".into(),
        });
    }
    draw_text(
        pixmap,
        &text,
        6.0,
        image_height as f32 + 4.0,
        width as f32 - 12.0,
        caption_height as f32 - 8.0,
        size,
        "left",
        false,
        [30, 30, 30, 255],
    );
}
fn text_overflows(text: &str, width: f32, height: f32, size: f32) -> bool {
    if width <= 0.0 || height <= 0.0 {
        return !text.is_empty();
    }
    ((text.chars().count() as f32 * size * 0.55 / width.max(1.0))
        .ceil()
        .max(1.0)
        * size
        * 1.2)
        > height
}
fn rgba(color: Color, opacity: f64) -> [u8; 4] {
    [
        (color.red() * 255.0) as u8,
        (color.green() * 255.0) as u8,
        (color.blue() * 255.0) as u8,
        (color.alpha() * opacity.clamp(0.0, 1.0) as f32 * 255.0) as u8,
    ]
}

struct TextRenderer {
    fonts: FontSystem,
    cache: SwashCache,
}
thread_local! { static TEXT: RefCell<TextRenderer> = RefCell::new(TextRenderer::new()); }
impl TextRenderer {
    fn new() -> Self {
        let mut database = fontdb::Database::new();
        database.load_font_data(FONT.to_vec());
        Self {
            fonts: FontSystem::new_with_locale_and_db("en-US".into(), database),
            cache: SwashCache::new(),
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        size: f32,
        align: &str,
        bold: bool,
        color: [u8; 4],
    ) {
        let mut buffer = Buffer::new(
            &mut self.fonts,
            Metrics::new(size.max(1.0), size.max(1.0) * 1.2),
        );
        buffer.set_size(Some(width.max(0.0)), Some(height.max(0.0)));
        let attrs = Attrs::new()
            .family(Family::Name("Noto Sans"))
            .weight(if bold { Weight::BOLD } else { Weight::NORMAL });
        buffer.set_text(
            text,
            &attrs,
            Shaping::Advanced,
            Some(match align {
                "center" => Align::Center,
                "right" => Align::Right,
                _ => Align::Left,
            }),
        );
        let (canvas_width, canvas_height) = (pixmap.width() as i64, pixmap.height() as i64);
        let pixels = pixmap.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            TextColor::rgba(color[0], color[1], color[2], color[3]),
            |gx, gy, gw, gh, glyph| {
                let [red, green, blue, alpha] = glyph.as_rgba();
                for row in 0..i64::from(gh) {
                    for column in 0..i64::from(gw) {
                        let px = x.floor() as i64 + i64::from(gx) + column;
                        let py = y.floor() as i64 + i64::from(gy) + row;
                        if px < 0 || py < 0 || px >= canvas_width || py >= canvas_height {
                            continue;
                        }
                        let index = ((py * canvas_width + px) * 4) as usize;
                        let Some(pixel) = pixels.get_mut(index..index + 4) else {
                            continue;
                        };
                        let coverage = alpha as f32 / 255.0;
                        let inverse = 1.0 - coverage;
                        pixel[0] = (red as f32 * coverage + pixel[0] as f32 * inverse) as u8;
                        pixel[1] = (green as f32 * coverage + pixel[1] as f32 * inverse) as u8;
                        pixel[2] = (blue as f32 * coverage + pixel[2] as f32 * inverse) as u8;
                        pixel[3] = (255.0 * coverage + pixel[3] as f32 * inverse) as u8;
                    }
                }
            },
        );
    }
}
#[allow(clippy::too_many_arguments)]
fn draw_text(
    pixmap: &mut Pixmap,
    text: &str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    size: f32,
    align: &str,
    bold: bool,
    color: [u8; 4],
) {
    TEXT.with(|renderer| {
        renderer
            .borrow_mut()
            .draw(pixmap, text, x, y, width, height, size, align, bold, color)
    });
}
