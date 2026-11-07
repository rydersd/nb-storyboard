use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageReader, Limits};
use tiny_skia::{IntSize, Pixmap};

use super::RenderError;
use super::text::NOTO_SANS;
use crate::{Fit, Rect};

const MAX_EDGE: u32 = 16_384;
const MAX_PIXELS_BYTES: u64 = 256 * 1024 * 1024;
static TEMPORARY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Hash)]
struct Crop {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

pub(super) struct Source {
    root: PathBuf,
    path: PathBuf,
    width: u32,
    height: u32,
    crop: Option<Crop>,
}

impl Source {
    pub(super) fn width(&self) -> u32 {
        self.crop.map_or(self.width, |crop| crop.right - crop.left)
    }
    pub(super) fn height(&self) -> u32 {
        self.crop.map_or(self.height, |crop| crop.bottom - crop.top)
    }

    pub(super) fn load(
        &self,
        target: Option<(u32, u32)>,
        fit: &Fit,
    ) -> Result<Pixmap, RenderError> {
        if let Some(target) = target
            && let Some(cached) = self.cached(target, fit)?
        {
            return Ok(cached);
        }
        let image = if is_svg(&self.path) {
            load_svg(&self.root, &self.path)?
        } else {
            load_raster(&self.path)?
        };
        let image = match self.crop {
            Some(crop) => crop_image(image, crop)?,
            None => image,
        };
        match target {
            Some(target) => self.resize_and_cache(image, target, fit),
            None => Ok(image),
        }
    }

    fn cached(&self, target: (u32, u32), fit: &Fit) -> Result<Option<Pixmap>, RenderError> {
        let Some(path) = self.cache_path(target, fit)? else {
            return Ok(None);
        };
        if path.is_file() {
            return match load_raster(&path) {
                Ok(image) => Ok(Some(image)),
                Err(_) => Ok(None),
            };
        }
        Ok(None)
    }

    fn resize_and_cache(
        &self,
        image: Pixmap,
        target: (u32, u32),
        fit: &Fit,
    ) -> Result<Pixmap, RenderError> {
        let (width, height) = target;
        if width == 0
            || height == 0
            || width > MAX_EDGE
            || height > MAX_EDGE
            || u64::from(width) * u64::from(height) * 4 > MAX_PIXELS_BYTES
        {
            return Ok(image);
        }
        let mut output = Pixmap::new(width, height)
            .ok_or_else(|| RenderError::Media("invalid resize dimensions".into()))?;
        output.draw_pixmap(
            0,
            0,
            image.as_ref(),
            &tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..tiny_skia::PixmapPaint::default()
            },
            tiny_skia::Transform::from_scale(
                width as f32 / image.width() as f32,
                height as f32 / image.height() as f32,
            ),
            None,
        );
        if let Some(path) = self.cache_path(target, fit)? {
            let temporary = path.with_extension(format!("png.{}.tmp", temporary_suffix()));
            if output.save_png(&temporary).is_ok() {
                let _ = fs::rename(&temporary, &path);
            }
            let _ = fs::remove_file(&temporary);
        }
        Ok(output)
    }

    fn cache_path(&self, target: (u32, u32), fit: &Fit) -> Result<Option<PathBuf>, RenderError> {
        let cache = self.root.join(".cache");
        if fs::symlink_metadata(&cache).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
            return Ok(None);
        }
        let images = cache.join("images");
        if fs::create_dir_all(&images).is_err()
            || fs::symlink_metadata(&images)
                .is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir())
        {
            return Ok(None);
        }
        let metadata = fs::metadata(&self.path).map_err(media)?;
        let mut hasher = DefaultHasher::new();
        (
            self.path.as_path(),
            metadata.len(),
            metadata.modified().ok(),
            target,
            fit_name(fit),
            self.crop,
        )
            .hash(&mut hasher);
        Ok(Some(images.join(format!("{:016x}.png", hasher.finish()))))
    }
}

pub(super) fn resize_target(width: f64, height: f64) -> Option<(u32, u32)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let width = width.ceil();
    let height = height.ceil();
    if width > f64::from(MAX_EDGE) || height > f64::from(MAX_EDGE) {
        return None;
    }
    let width = width as u32;
    let height = height as u32;
    (u64::from(width) * u64::from(height) * 4 <= MAX_PIXELS_BYTES).then_some((width, height))
}

pub(super) fn source(root: &Path, src: &str, crop: Option<&Rect>) -> Result<Source, RenderError> {
    let root = root.canonicalize().map_err(media)?;
    let path = contained(&root, &root.join(src))?;
    let (width, height) = source_dimensions(&root, &path)?;
    let crop = crop
        .map(|crop| crop_bounds(crop, width, height))
        .transpose()?;
    Ok(Source {
        root,
        path,
        width,
        height,
        crop,
    })
}

fn source_dimensions(root: &Path, path: &Path) -> Result<(u32, u32), RenderError> {
    if is_svg(path) {
        let tree = svg_tree(root, path)?;
        let size = tree.size().to_int_size();
        check_dimensions(size.width(), size.height())?;
        Ok((size.width(), size.height()))
    } else {
        let mut reader = ImageReader::open(path)
            .map_err(media)?
            .with_guessed_format()
            .map_err(media)?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_EDGE);
        limits.max_image_height = Some(MAX_EDGE);
        limits.max_alloc = Some(MAX_PIXELS_BYTES);
        reader.limits(limits);
        let (width, height) = reader.into_dimensions().map_err(media)?;
        check_dimensions(width, height)?;
        Ok((width, height))
    }
}

fn load_raster(path: &Path) -> Result<Pixmap, RenderError> {
    let mut reader = ImageReader::open(path)
        .map_err(media)?
        .with_guessed_format()
        .map_err(media)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(MAX_PIXELS_BYTES);
    reader.limits(limits);
    let image = reader.decode().map_err(media)?.into_rgba8();
    let (width, height) = image.dimensions();
    pixmap_from_rgba(image.into_raw(), width, height)
}

fn load_svg(root: &Path, path: &Path) -> Result<Pixmap, RenderError> {
    let tree = svg_tree(root, path)?;
    let size = tree.size().to_int_size();
    check_dimensions(size.width(), size.height())?;
    let mut pixmap = Pixmap::new(size.width(), size.height())
        .ok_or_else(|| RenderError::Media("invalid SVG dimensions".into()))?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    Ok(pixmap)
}

fn svg_tree(root: &Path, path: &Path) -> Result<resvg::usvg::Tree, RenderError> {
    let data = fs::read(path).map_err(media)?;
    let mut options = resvg::usvg::Options {
        resources_dir: path.parent().map(Path::to_path_buf),
        font_family: "Noto Sans".into(),
        ..Default::default()
    };
    options.fontdb_mut().load_font_data(NOTO_SANS.to_vec());
    let root = root.to_path_buf();
    options.image_href_resolver.resolve_string = Box::new(move |href, options| {
        let href = Path::new(href);
        if href.is_absolute() {
            return None;
        }
        let path = options.get_abs_path(href).canonicalize().ok()?;
        if !path.starts_with(&root) {
            return None;
        }
        (resvg::usvg::ImageHrefResolver::default_string_resolver())(
            path.to_string_lossy().as_ref(),
            options,
        )
    });
    resvg::usvg::Tree::from_data(&data, &options)
        .map_err(|error| RenderError::Media(error.to_string()))
}

fn crop_bounds(crop: &Rect, image_width: u32, image_height: u32) -> Result<Crop, RenderError> {
    if ![crop.x, crop.y, crop.width, crop.height]
        .into_iter()
        .all(f64::is_finite)
        || crop.width <= 0.0
        || crop.height <= 0.0
    {
        return Err(RenderError::Render("invalid image crop".into()));
    }
    let left = crop.x.floor().max(0.0) as u32;
    let top = crop.y.floor().max(0.0) as u32;
    let right = (crop.x + crop.width).ceil().min(f64::from(image_width)) as u32;
    let bottom = (crop.y + crop.height).ceil().min(f64::from(image_height)) as u32;
    if right <= left || bottom <= top {
        return Err(RenderError::Render("image crop is outside media".into()));
    }
    Ok(Crop {
        left,
        top,
        right,
        bottom,
    })
}

fn crop_image(image: Pixmap, crop: Crop) -> Result<Pixmap, RenderError> {
    let width = crop.right - crop.left;
    let height = crop.bottom - crop.top;
    let len = usize::try_from(width)
        .ok()
        .and_then(|width| {
            usize::try_from(height)
                .ok()
                .and_then(|height| width.checked_mul(height))
        })
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| RenderError::Render("image crop too large".into()))?;
    let mut pixels = vec![0; len];
    for row in 0..height as usize {
        let source = ((crop.top as usize + row) * image.width() as usize + crop.left as usize) * 4;
        let destination = row * width as usize * 4;
        pixels[destination..destination + width as usize * 4]
            .copy_from_slice(&image.data()[source..source + width as usize * 4]);
    }
    Pixmap::from_vec(
        pixels,
        IntSize::from_wh(width, height)
            .ok_or_else(|| RenderError::Render("invalid image crop".into()))?,
    )
    .ok_or_else(|| RenderError::Render("invalid image crop".into()))
}

fn pixmap_from_rgba(mut pixels: Vec<u8>, width: u32, height: u32) -> Result<Pixmap, RenderError> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        pixel[0] = (u16::from(pixel[0]) * alpha / 255) as u8;
        pixel[1] = (u16::from(pixel[1]) * alpha / 255) as u8;
        pixel[2] = (u16::from(pixel[2]) * alpha / 255) as u8;
    }
    Pixmap::from_vec(
        pixels,
        IntSize::from_wh(width, height)
            .ok_or_else(|| RenderError::Media("zero-sized image".into()))?,
    )
    .ok_or_else(|| RenderError::Media("invalid image pixels".into()))
}

fn check_dimensions(width: u32, height: u32) -> Result<(), RenderError> {
    if width == 0
        || height == 0
        || width > MAX_EDGE
        || height > MAX_EDGE
        || u64::from(width) * u64::from(height) * 4 > MAX_PIXELS_BYTES
    {
        Err(RenderError::Media("image exceeds image limits".into()))
    } else {
        Ok(())
    }
}
fn fit_name(fit: &Fit) -> &'static str {
    match fit {
        Fit::Contain => "contain",
        Fit::Cover => "cover",
        Fit::Fill => "fill",
    }
}
fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}
fn contained(root: &Path, path: &Path) -> Result<PathBuf, RenderError> {
    let path = path.canonicalize().map_err(media)?;
    if path.starts_with(root) {
        Ok(path)
    } else {
        Err(RenderError::Media("asset escapes project root".into()))
    }
}
fn temporary_suffix() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        TEMPORARY_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}
fn media(error: impl std::fmt::Display) -> RenderError {
    RenderError::Media(error.to_string())
}
