//! The stable, file-format layer for storyboard projects.

pub mod compile;
pub mod footprint;
pub mod ids;
pub mod model;
pub mod ops;
pub mod validate;

pub use compile::{
    CompileError, CompileWarning, Compiled, CompiledItem, Sample, compile_active, compile_cut,
    compile_story, sample,
};
pub use model::*;
pub use ops::{Applied, Op, OpError, OpIssue, Patch, RefTarget, RestoreChange, apply};
pub use validate::{ValidationIssue, validate};

/// Parses exactly the SVG/CSS color subset accepted by the renderer.
pub fn parse_color(value: &str) -> Option<svgtypes::Color> {
    value.parse().ok()
}
