pub const SCHEMA: &str = "storyboard/v1";
pub(crate) const MAX_FONT_SIZE: f64 = 4096.0;
pub(crate) const MAX_LAYER_GEOMETRY: f64 = 1_000_000.0;

pub mod compile;
pub mod describe;
pub mod footprint;
pub mod ids;
pub mod model;
pub mod ops;
#[cfg(feature = "render")]
pub mod render;
pub mod validate;

pub use compile::{CompileError, Compiled, Sample, Segment, compile_cut, frames_of, sample};
pub use describe::{StickyFilter, cut, frame, project, scene, stickies};
pub use footprint::{Footprint, footprints, overlaps};
pub use ids::{is_safe_media_path, is_valid_id};
pub use model::*;
pub use ops::{KeyframeField, OccurrencePatch, Op, OpError, TextField, apply};
#[cfg(feature = "render")]
pub use render::{RenderError, RenderOptions, render_frame, render_height};
pub use validate::{Issue, MAX_CUT_DEPTH, validate, validate_author};

pub(crate) fn parse_color(value: &str) -> Option<[u8; 4]> {
    use std::str::FromStr;

    svgtypes::Color::from_str(value)
        .ok()
        .map(|color| [color.red, color.green, color.blue, color.alpha])
}
