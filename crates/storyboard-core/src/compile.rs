//! Deterministic sequence compilation for story order and cuts.

use std::fmt;

use crate::{Clip, ClipSource, Project};

pub const MAX_CUT_NESTING: usize = 20;
pub const MAX_COMPILED_ITEMS: usize = 10_000;
const MAX_SEQUENCE_SECONDS: u64 = 10 * 60 * 60;

/// One contiguous interval of a shot in a compiled sequence. `end` is exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledItem {
    pub start: u64,
    pub end: u64,
    pub shot: String,
    pub take: String,
    pub offset: u64,
}

/// A non-fatal adjustment made while compiling an otherwise usable sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileWarning {
    pub field: String,
    pub message: String,
}

/// A compiled sequence. Frames not covered by an item are black padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiled {
    pub fps: u32,
    pub frames: u64,
    pub items: Vec<CompiledItem>,
    pub warnings: Vec<CompileWarning>,
}

/// The exact shot and take visible at a sampled frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample<'a> {
    pub shot: &'a str,
    pub take: &'a str,
    pub offset: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    UnknownCut { cut: String },
    UnknownShot { shot: String },
    UnknownTake { shot: String, take: String },
    Cycle { cuts: Vec<String> },
    Limit { field: String, message: String },
    InvalidDuration { field: String, message: String },
    Arithmetic { field: String },
}

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCut { cut } => write!(formatter, "unknown cut {cut}"),
            Self::UnknownShot { shot } => write!(formatter, "unknown shot {shot}"),
            Self::UnknownTake { shot, take } => {
                write!(formatter, "unknown take {take} for shot {shot}")
            }
            Self::Cycle { cuts } => write!(formatter, "cut cycle: {}", cuts.join(" -> ")),
            Self::Limit { message, .. } | Self::InvalidDuration { message, .. } => {
                formatter.write_str(message)
            }
            Self::Arithmetic { field } => write!(formatter, "frame arithmetic overflow at {field}"),
        }
    }
}

impl std::error::Error for CompileError {}

/// Compiles scenes and shots in document order using each shot's selected take.
pub fn compile_story(project: &Project) -> Result<Compiled, CompileError> {
    let mut sequence = Sequence::empty();
    for scene in &project.scenes {
        for shot in &scene.shots {
            let item = shot_sequence(project, &shot.id, None)?;
            append_sequence(project, &mut sequence, item, "story")?;
        }
    }
    Ok(sequence.finish(project.fps))
}

/// Compiles a named cut, expanding nested cuts in place.
pub fn compile_cut(project: &Project, cut: &str) -> Result<Compiled, CompileError> {
    let mut stack = Vec::with_capacity(MAX_CUT_NESTING);
    let sequence = cut_sequence(project, cut, 1, &mut stack)?;
    Ok(sequence.finish(project.fps))
}

/// Compiles the active cut, or story order when no cut is active.
pub fn compile_active(project: &Project) -> Result<Compiled, CompileError> {
    match &project.active_cut {
        Some(cut) => compile_cut(project, cut),
        None => compile_story(project),
    }
}

/// Returns the exact shot frame visible at `frame`; `None` denotes black padding or the end.
pub fn sample(compiled: &Compiled, frame: u64) -> Option<Sample<'_>> {
    compiled.items.iter().find_map(|item| {
        (item.start <= frame && frame < item.end).then(|| Sample {
            shot: &item.shot,
            take: &item.take,
            offset: item.offset + (frame - item.start),
        })
    })
}

#[derive(Clone, Debug)]
struct Sequence {
    duration: u64,
    items: Vec<CompiledItem>,
    warnings: Vec<CompileWarning>,
}

impl Sequence {
    fn empty() -> Self {
        Self {
            duration: 0,
            items: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn finish(self, fps: u32) -> Compiled {
        Compiled {
            fps,
            frames: self.duration,
            items: self.items,
            warnings: self.warnings,
        }
    }
}

fn cut_sequence(
    project: &Project,
    cut_id: &str,
    depth: usize,
    stack: &mut Vec<String>,
) -> Result<Sequence, CompileError> {
    if depth > MAX_CUT_NESTING {
        return Err(CompileError::Limit {
            field: "nesting depth".into(),
            message: format!("cut nesting depth may not exceed {MAX_CUT_NESTING}"),
        });
    }
    if let Some(index) = stack.iter().position(|active| active == cut_id) {
        let mut cuts = stack[index..].to_vec();
        cuts.push(cut_id.into());
        return Err(CompileError::Cycle { cuts });
    }
    let cut = project
        .cuts
        .iter()
        .find(|candidate| candidate.id == cut_id)
        .ok_or_else(|| CompileError::UnknownCut { cut: cut_id.into() })?;

    stack.push(cut_id.into());
    let result = (|| {
        let mut sequence = Sequence::empty();
        for clip in &cut.clips {
            let clip_sequence = clip_sequence(project, clip, depth, stack)?;
            append_sequence(
                project,
                &mut sequence,
                clip_sequence,
                &format!("cut {cut_id}"),
            )?;
        }
        Ok(sequence)
    })();
    stack.pop();
    result
}

fn clip_sequence(
    project: &Project,
    clip: &Clip,
    depth: usize,
    stack: &mut Vec<String>,
) -> Result<Sequence, CompileError> {
    let source = match &clip.source {
        ClipSource::Shot(source) => shot_sequence(project, &source.shot, source.take.as_deref())?,
        ClipSource::Cut(source) => cut_sequence(project, &source.cut, depth + 1, stack)?,
    };
    let trimmed = trim_sequence(source, clip)?;
    slot_sequence(project, trimmed, clip)
}

fn shot_sequence(
    project: &Project,
    shot_id: &str,
    requested_take: Option<&str>,
) -> Result<Sequence, CompileError> {
    let shot = project
        .scenes
        .iter()
        .flat_map(|scene| &scene.shots)
        .find(|candidate| candidate.id == shot_id)
        .ok_or_else(|| CompileError::UnknownShot {
            shot: shot_id.into(),
        })?;
    let take = requested_take.unwrap_or(&shot.selected_take);
    if !shot.takes.iter().any(|candidate| candidate.id == take) {
        return Err(CompileError::UnknownTake {
            shot: shot_id.into(),
            take: take.into(),
        });
    }
    let duration = duration_to_frames(project, shot.duration, &format!("shot {shot_id}.duration"))?;
    ensure_sequence_duration(project, duration, &format!("shot {shot_id}"))?;

    let mut sequence = Sequence::empty();
    if duration != 0 {
        push_item(
            &mut sequence.items,
            CompiledItem {
                start: 0,
                end: duration,
                shot: shot_id.into(),
                take: take.into(),
                offset: 0,
            },
        )?;
    }
    sequence.duration = duration;
    Ok(sequence)
}

fn trim_sequence(mut source: Sequence, clip: &Clip) -> Result<Sequence, CompileError> {
    let requested_end = clip.out_frame.unwrap_or(source.duration);
    let start = clip.in_frame.min(source.duration);
    let mut end = requested_end.min(source.duration);
    if clip.in_frame > source.duration {
        source.warnings.push(CompileWarning {
            field: format!("clip {}.in", clip.id),
            message: "in is beyond the source; the clip has no source frames".into(),
        });
    }
    if requested_end > source.duration {
        source.warnings.push(CompileWarning {
            field: format!("clip {}.out", clip.id),
            message: "out is beyond the source and was clipped".into(),
        });
    }
    if requested_end < clip.in_frame {
        source.warnings.push(CompileWarning {
            field: format!("clip {}.out", clip.id),
            message: "out precedes in; the clip has no source frames".into(),
        });
        end = start;
    }

    let mut trimmed = Sequence::empty();
    trimmed.warnings = source.warnings;
    for item in source.items {
        let item_start = item.start.max(start);
        let item_end = item.end.min(end);
        if item_start >= item_end {
            continue;
        }
        let offset = item
            .offset
            .checked_add(item_start - item.start)
            .ok_or_else(|| CompileError::Arithmetic {
                field: format!("clip {} offset", clip.id),
            })?;
        push_item(
            &mut trimmed.items,
            CompiledItem {
                start: item_start - start,
                end: item_end - start,
                shot: item.shot,
                take: item.take,
                offset,
            },
        )?;
    }
    trimmed.duration = end - start;
    Ok(trimmed)
}

fn slot_sequence(
    project: &Project,
    mut source: Sequence,
    clip: &Clip,
) -> Result<Sequence, CompileError> {
    let Some(slot) = clip.slot else {
        return Ok(source);
    };
    ensure_sequence_duration(project, slot, &format!("clip {}.slot", clip.id))?;
    if slot < source.duration {
        source.warnings.push(CompileWarning {
            field: format!("clip {}.slot", clip.id),
            message: "slot cuts source content".into(),
        });
        for item in &mut source.items {
            item.end = item.end.min(slot);
        }
        source.items.retain(|item| item.start < item.end);
    } else if slot > source.duration {
        source.warnings.push(CompileWarning {
            field: format!("clip {}.slot", clip.id),
            message: "slot pads remaining frames with black".into(),
        });
    }
    source.duration = slot;
    Ok(source)
}

fn append_sequence(
    project: &Project,
    target: &mut Sequence,
    mut source: Sequence,
    field: &str,
) -> Result<(), CompileError> {
    let start = target.duration;
    let duration = start
        .checked_add(source.duration)
        .ok_or_else(|| CompileError::Arithmetic {
            field: field.into(),
        })?;
    ensure_sequence_duration(project, duration, field)?;
    if source.items.len() > MAX_COMPILED_ITEMS - target.items.len() {
        return Err(CompileError::Limit {
            field: "compiled items".into(),
            message: format!("a sequence may not exceed {MAX_COMPILED_ITEMS} compiled items"),
        });
    }
    for mut item in source.items.drain(..) {
        item.start = start
            .checked_add(item.start)
            .ok_or_else(|| CompileError::Arithmetic {
                field: field.into(),
            })?;
        item.end = start
            .checked_add(item.end)
            .ok_or_else(|| CompileError::Arithmetic {
                field: field.into(),
            })?;
        push_item(&mut target.items, item)?;
    }
    target.duration = duration;
    target.warnings.append(&mut source.warnings);
    Ok(())
}

fn push_item(items: &mut Vec<CompiledItem>, item: CompiledItem) -> Result<(), CompileError> {
    if items.len() == MAX_COMPILED_ITEMS {
        return Err(CompileError::Limit {
            field: "compiled items".into(),
            message: format!("a sequence may not exceed {MAX_COMPILED_ITEMS} compiled items"),
        });
    }
    if items.len() == items.capacity() {
        let additional = (items.capacity().max(1)).min(MAX_COMPILED_ITEMS - items.len());
        items.reserve_exact(additional);
    }
    items.push(item);
    Ok(())
}

fn duration_to_frames(project: &Project, duration: f64, field: &str) -> Result<u64, CompileError> {
    if !duration.is_finite() || duration < 0.0 {
        return Err(CompileError::InvalidDuration {
            field: field.into(),
            message: format!("{field} must be a finite non-negative duration"),
        });
    }
    let frames = duration * f64::from(project.fps);
    if !frames.is_finite() || frames.round() > u64::MAX as f64 {
        return Err(CompileError::InvalidDuration {
            field: field.into(),
            message: format!("{field} cannot be represented as frames"),
        });
    }
    Ok(frames.round() as u64)
}

fn ensure_sequence_duration(
    project: &Project,
    duration: u64,
    field: &str,
) -> Result<(), CompileError> {
    let maximum = MAX_SEQUENCE_SECONDS
        .checked_mul(u64::from(project.fps))
        .ok_or_else(|| CompileError::Arithmetic {
            field: field.into(),
        })?;
    if duration > maximum {
        return Err(CompileError::Limit {
            field: "sequence duration".into(),
            message: "a sequence may not exceed 10 hours".into(),
        });
    }
    Ok(())
}
