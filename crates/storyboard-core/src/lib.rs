//! The stable, file-format layer for storyboard projects.

pub mod ids;
pub mod model;
pub mod validate;

pub use model::*;
pub use validate::{ValidationIssue, validate};

/// Parses exactly the SVG/CSS color subset accepted by the renderer.
pub fn parse_color(value: &str) -> Option<svgtypes::Color> {
    value.parse().ok()
}
