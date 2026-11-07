use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, fontdb,
};
use std::cell::RefCell;
use tiny_skia::Pixmap;

pub(super) const NOTO_SANS: &[u8] = include_bytes!("NotoSans-Variable.ttf");
const _: &[u8] = include_bytes!("OFL.txt");

pub(super) struct TextRenderer {
    fonts: FontSystem,
    cache: SwashCache,
}

thread_local! { static RENDERER: RefCell<TextRenderer> = RefCell::new(TextRenderer::new()); }

impl TextRenderer {
    pub(super) fn new() -> Self {
        let mut database = fontdb::Database::new();
        database.load_font_data(NOTO_SANS.to_vec());
        Self {
            fonts: FontSystem::new_with_locale_and_db("en-US".into(), database),
            cache: SwashCache::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        size: f32,
        align: &str,
        color: [u8; 4],
        opacity: f32,
    ) {
        RENDERER.with(|renderer| {
            renderer.borrow_mut().draw_inner(
                pixmap, text, x, y, width, height, size, align, color, opacity,
            )
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inner(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        size: f32,
        align: &str,
        color: [u8; 4],
        opacity: f32,
    ) {
        let mut buffer = Buffer::new(
            &mut self.fonts,
            Metrics::new(size.max(1.0), size.max(1.0) * 1.2),
        );
        buffer.set_size(Some(width.max(0.0)), Some(height.max(0.0)));
        buffer.set_text(
            text,
            &Attrs::new().family(Family::Name("Noto Sans")),
            Shaping::Advanced,
            Some(match align {
                "center" => Align::Center,
                "right" => Align::Right,
                _ => Align::Left,
            }),
        );
        let color = Color::rgba(color[0], color[1], color[2], color[3]);
        let canvas_width = i64::from(pixmap.width());
        let canvas_height = i64::from(pixmap.height());
        let origin_x = x.floor() as i64;
        let origin_y = y.floor() as i64;
        let pixels = pixmap.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            color,
            |gx, gy, gw, gh, glyph| {
                let [red, green, blue, alpha] = glyph.as_rgba();
                for row in 0..i64::from(gh) {
                    for column in 0..i64::from(gw) {
                        let px = origin_x + i64::from(gx) + column;
                        let py = origin_y + i64::from(gy) + row;
                        if px < 0 || py < 0 || px >= canvas_width || py >= canvas_height {
                            continue;
                        }
                        let Some(index) = usize::try_from(py)
                            .ok()
                            .and_then(|py| py.checked_mul(canvas_width as usize))
                            .and_then(|row| row.checked_add(px as usize))
                            .and_then(|pixel| pixel.checked_mul(4))
                        else {
                            continue;
                        };
                        let Some(pixel) = pixels.get_mut(index..index + 4) else {
                            continue;
                        };
                        let coverage = f32::from(alpha) / 255.0 * opacity;
                        let inverse = 1.0 - coverage;
                        pixel[0] =
                            (f32::from(red) * coverage + f32::from(pixel[0]) * inverse) as u8;
                        pixel[1] =
                            (f32::from(green) * coverage + f32::from(pixel[1]) * inverse) as u8;
                        pixel[2] =
                            (f32::from(blue) * coverage + f32::from(pixel[2]) * inverse) as u8;
                        pixel[3] = (255.0 * coverage + f32::from(pixel[3]) * inverse) as u8;
                    }
                }
            },
        );
    }
}
