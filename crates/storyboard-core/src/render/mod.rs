mod image;
mod text;

use std::path::Path;

use thiserror::Error;
use tiny_skia::{Color, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

use crate::{Fit, Layer, LayerKind, MAX_FONT_SIZE, MAX_LAYER_GEOMETRY, Project, parse_color};

use self::text::TextRenderer;

const MAX_CANVAS_PIXELS: u64 = 64_000_000;
const MAX_LAYOUT_WIDTH: f64 = 65_536.0;
const BOX_DASH_MARGIN: f64 = 16.0;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("frame not found: {0}/{1}/{2}")]
    Frame(String, String, String),
    #[error("media error: {0}")]
    Media(String),
    #[error("render error: {0}")]
    Render(String),
}

pub struct RenderOptions {
    pub width: u32,
}

pub fn render_height(
    width: u32,
    format_width: u32,
    format_height: u32,
) -> Result<u32, RenderError> {
    width
        .checked_mul(format_height)
        .filter(|_| format_width != 0)
        .map(|height| (height / format_width).max(1))
        .ok_or_else(|| RenderError::Render("height overflow".into()))
}

pub fn render_frame(
    project: &Project,
    project_root: &Path,
    scene_id: &str,
    take_id: &str,
    keyframe_id: &str,
    opts: &RenderOptions,
) -> Result<Vec<u8>, RenderError> {
    if opts.width == 0 {
        return Err(RenderError::Render("invalid width".into()));
    }
    let height = render_height(opts.width, project.format.width, project.format.height)?;
    if u64::from(opts.width) * u64::from(height) > MAX_CANVAS_PIXELS {
        return Err(RenderError::Render("canvas exceeds 64 megapixels".into()));
    }
    let scene = project
        .scenes
        .iter()
        .find(|scene| scene.id == scene_id)
        .ok_or_else(|| RenderError::Frame(scene_id.into(), take_id.into(), keyframe_id.into()))?;
    let take = scene
        .takes
        .iter()
        .find(|take| take.id == take_id)
        .ok_or_else(|| RenderError::Frame(scene_id.into(), take_id.into(), keyframe_id.into()))?;
    let keyframe = take
        .body
        .keyframes
        .iter()
        .find(|keyframe| keyframe.id == keyframe_id)
        .ok_or_else(|| RenderError::Frame(scene_id.into(), take_id.into(), keyframe_id.into()))?;
    let mut pixmap = Pixmap::new(opts.width, height)
        .ok_or_else(|| RenderError::Render("canvas too large".into()))?;
    pixmap.fill(render_color(&keyframe.background)?);
    let scale = f64::from(opts.width) / f64::from(project.format.width);
    for layer in &keyframe.layers {
        if layer.hidden {
            continue;
        }
        if let Some(rect) = layer_rect(layer, scale, pixmap.width(), pixmap.height())? {
            draw_layer(&mut pixmap, project_root, layer, rect, scale)?;
        }
    }
    pixmap
        .encode_png()
        .map_err(|error| RenderError::Render(error.to_string()))
}

#[derive(Clone, Copy)]
struct LayerRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    clip_x: f32,
    clip_y: f32,
    clip_width: f32,
    clip_height: f32,
}

fn layer_rect(
    layer: &Layer,
    scale: f64,
    canvas_width: u32,
    canvas_height: u32,
) -> Result<Option<LayerRect>, RenderError> {
    if ![layer.x, layer.y, layer.width, layer.height]
        .into_iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_LAYER_GEOMETRY)
    {
        return Err(RenderError::Render(
            "layer geometry exceeds project limit".into(),
        ));
    }
    if matches!(&layer.kind, LayerKind::Text { font_size, .. } if !font_size.is_finite() || *font_size > MAX_FONT_SIZE)
    {
        return Err(RenderError::Render(
            "font size exceeds project limit".into(),
        ));
    }
    let x = scale_f64(layer.x, scale)?;
    let y = scale_f64(layer.y, scale)?;
    let width = scale_f64(layer.width, scale)?;
    let height = scale_f64(layer.height, scale)?;
    if [x, y, width, height]
        .into_iter()
        .any(|value| value.abs() > f64::from(f32::MAX))
    {
        return Err(RenderError::Render(
            "layer rectangle overflows renderer".into(),
        ));
    }
    if width <= 0.0 || height <= 0.0 {
        return Ok(None);
    }
    let canvas_width = f64::from(canvas_width);
    let canvas_height = f64::from(canvas_height);
    let right = (x + width).clamp(0.0, canvas_width);
    let bottom = (y + height).clamp(0.0, canvas_height);
    let left = x.clamp(0.0, canvas_width);
    let top = y.clamp(0.0, canvas_height);
    if !(right > left && bottom > top) {
        return Ok(None);
    }
    Ok(Some(LayerRect {
        x,
        y,
        width,
        height,
        clip_x: left as f32,
        clip_y: top as f32,
        clip_width: (right - left) as f32,
        clip_height: (bottom - top) as f32,
    }))
}

fn draw_layer(
    pixmap: &mut Pixmap,
    root: &Path,
    layer: &Layer,
    rect: LayerRect,
    scale: f64,
) -> Result<(), RenderError> {
    let opacity = layer.opacity.clamp(0.0, 1.0) as f32;
    match &layer.kind {
        LayerKind::Solid { fill } => fill_rect(
            pixmap,
            rect.clip_x,
            rect.clip_y,
            rect.clip_width,
            rect.clip_height,
            render_color(fill)?,
            opacity,
        ),
        LayerKind::Image { src, fit, crop } => {
            draw_image(pixmap, root, src, fit, crop.as_ref(), rect, opacity)?
        }
        LayerKind::Text {
            text: value,
            font_size,
            align,
            color,
            ..
        } => {
            let size = scaled(*font_size, scale)?;
            TextRenderer::draw(
                pixmap,
                value,
                f32_value(rect.x)?,
                f32_value(rect.y)?,
                f32_value(rect.width.min(MAX_LAYOUT_WIDTH))?,
                f32_value(rect.height)?,
                size,
                align,
                color_bytes(color)?,
                opacity,
            );
        }
        LayerKind::Box => box_layer(pixmap, layer, rect, opacity)?,
    }
    Ok(())
}

fn draw_image(
    pixmap: &mut Pixmap,
    root: &Path,
    src: &str,
    fit: &Fit,
    crop: Option<&crate::Rect>,
    rect: LayerRect,
    opacity: f32,
) -> Result<(), RenderError> {
    let source = image::source(root, src, crop)?;
    let (draw_width, draw_height, draw_x, draw_y) = fit_rect(
        fit,
        f64::from(source.width()),
        f64::from(source.height()),
        rect.x,
        rect.y,
        rect.width,
        rect.height,
    )?;
    let image = source.load(image::resize_target(draw_width, draw_height), fit)?;
    let transform = Transform::from_row(
        f32_value(draw_width / f64::from(image.width()))?,
        0.0,
        0.0,
        f32_value(draw_height / f64::from(image.height()))?,
        f32_value(draw_x)?,
        f32_value(draw_y)?,
    );
    let Some(mask) = layer_mask(pixmap.width(), pixmap.height(), rect)? else {
        return Ok(());
    };
    pixmap.draw_pixmap(
        0,
        0,
        image.as_ref(),
        &PixmapPaint {
            opacity,
            quality: tiny_skia::FilterQuality::Bilinear,
            ..PixmapPaint::default()
        },
        transform,
        Some(&mask),
    );
    Ok(())
}

fn layer_mask(width: u32, height: u32, rect: LayerRect) -> Result<Option<Mask>, RenderError> {
    let width_usize =
        usize::try_from(width).map_err(|_| RenderError::Render("canvas too wide".into()))?;
    let height_usize =
        usize::try_from(height).map_err(|_| RenderError::Render("canvas too high".into()))?;
    let len = width_usize
        .checked_mul(height_usize)
        .ok_or_else(|| RenderError::Render("canvas mask too large".into()))?;
    let left = rect.clip_x.floor() as usize;
    let top = rect.clip_y.floor() as usize;
    let right = (rect.clip_x + rect.clip_width).ceil() as usize;
    let bottom = (rect.clip_y + rect.clip_height).ceil() as usize;
    if left >= right || top >= bottom {
        return Ok(None);
    }
    if right > width_usize || bottom > height_usize {
        return Err(RenderError::Render(
            "invalid clipped layer rectangle".into(),
        ));
    }
    let mut data = vec![0; len];
    for row in top..bottom {
        let start = row
            .checked_mul(width_usize)
            .and_then(|index| index.checked_add(left))
            .ok_or_else(|| RenderError::Render("canvas mask overflow".into()))?;
        let end = row
            .checked_mul(width_usize)
            .and_then(|index| index.checked_add(right))
            .ok_or_else(|| RenderError::Render("canvas mask overflow".into()))?;
        data.get_mut(start..end)
            .ok_or_else(|| RenderError::Render("canvas mask range".into()))?
            .fill(255);
    }
    Mask::from_vec(
        data,
        tiny_skia::IntSize::from_wh(width, height)
            .ok_or_else(|| RenderError::Render("invalid canvas size".into()))?,
    )
    .map(Some)
    .ok_or_else(|| RenderError::Render("invalid canvas mask".into()))
}

fn fill_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
    opacity: f32,
) {
    if let Some(rect) = Rect::from_xywh(x, y, width, height) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(
            (color.red() * 255.0) as u8,
            (color.green() * 255.0) as u8,
            (color.blue() * 255.0) as u8,
            (color.alpha() * 255.0 * opacity) as u8,
        );
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn box_layer(
    pixmap: &mut Pixmap,
    layer: &Layer,
    rect: LayerRect,
    opacity: f32,
) -> Result<(), RenderError> {
    let Some(stroke_rect) = bounded_box_rect(pixmap.width(), pixmap.height(), rect)? else {
        return Ok(());
    };
    let mut path = PathBuilder::new();
    path.push_rect(stroke_rect);
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 196, 0, (opacity * 255.0) as u8);
    let stroke = Stroke {
        width: 1.0,
        dash: Some(tiny_skia::StrokeDash::new(vec![4.0, 4.0], 0.0).expect("static dash")),
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path
            .finish()
            .ok_or_else(|| RenderError::Render("invalid box path".into()))?,
        &paint,
        &stroke,
        Transform::identity(),
        None,
    );
    let label = if layer.label.is_empty() {
        layer
            .extra
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("")
    } else {
        &layer.label
    };
    TextRenderer::draw(
        pixmap,
        label,
        f32_value(rect.x + 3.0)?,
        f32_value(rect.y + 3.0)?,
        f32_value((rect.width - 6.0).clamp(0.0, MAX_LAYOUT_WIDTH))?,
        16.0,
        12.0,
        "left",
        [255, 196, 0, 255],
        opacity,
    );
    Ok(())
}

fn bounded_box_rect(
    canvas_width: u32,
    canvas_height: u32,
    rect: LayerRect,
) -> Result<Option<Rect>, RenderError> {
    let left = rect.x.max(-BOX_DASH_MARGIN);
    let top = rect.y.max(-BOX_DASH_MARGIN);
    let right = (rect.x + rect.width).min(f64::from(canvas_width) + BOX_DASH_MARGIN);
    let bottom = (rect.y + rect.height).min(f64::from(canvas_height) + BOX_DASH_MARGIN);
    if right <= left || bottom <= top {
        return Ok(None);
    }
    Rect::from_ltrb(
        f32_value(left)?,
        f32_value(top)?,
        f32_value(right)?,
        f32_value(bottom)?,
    )
    .map(Some)
    .ok_or_else(|| RenderError::Render("invalid box rectangle".into()))
}

fn fit_rect(
    fit: &Fit,
    image_width: f64,
    image_height: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(f64, f64, f64, f64), RenderError> {
    let (scale_x, scale_y) = match fit {
        Fit::Fill => (width / image_width, height / image_height),
        Fit::Contain => {
            let scale = (width / image_width).min(height / image_height);
            (scale, scale)
        }
        Fit::Cover => {
            let scale = (width / image_width).max(height / image_height);
            (scale, scale)
        }
    };
    let draw_width = image_width * scale_x;
    let draw_height = image_height * scale_y;
    let draw_x = x + (width - draw_width) / 2.0;
    let draw_y = y + (height - draw_height) / 2.0;
    if [draw_width, draw_height, draw_x, draw_y]
        .into_iter()
        .all(f64::is_finite)
        && draw_width > 0.0
        && draw_height > 0.0
    {
        Ok((draw_width, draw_height, draw_x, draw_y))
    } else {
        Err(RenderError::Render(
            "image geometry overflows renderer".into(),
        ))
    }
}

fn render_color(value: &str) -> Result<Color, RenderError> {
    let [r, g, b, a] = color_bytes(value)?;
    Ok(Color::from_rgba8(r, g, b, a))
}
fn color_bytes(value: &str) -> Result<[u8; 4], RenderError> {
    parse_color(value).ok_or_else(|| RenderError::Render(format!("unsupported color {value}")))
}
fn scaled(value: f64, scale: f64) -> Result<f32, RenderError> {
    f32_value(scale_f64(value, scale)?)
}
fn scale_f64(value: f64, scale: f64) -> Result<f64, RenderError> {
    let value = value * scale;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RenderError::Render(
            "layer rectangle overflows renderer".into(),
        ))
    }
}
fn f32_value(value: f64) -> Result<f32, RenderError> {
    if value.is_finite() && value.abs() <= f64::from(f32::MAX) {
        Ok(value as f32)
    } else {
        Err(RenderError::Render("renderer coordinate overflows".into()))
    }
}
