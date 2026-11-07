//! Deterministic sequence compilation for story order and cuts.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use crate::{Clip, ClipSource, Project};

pub const MAX_CUT_NESTING: usize = 20;
pub const MAX_COMPILED_ITEMS: usize = 10_000;
pub const MAX_COMPILE_WARNINGS: usize = 256;
const MAX_SEQUENCE_SECONDS: u64 = 10 * 60 * 60;

/// One contiguous interval of a shot in a compiled sequence. `end` is exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledItem {
    pub start: u64,
    pub end: u64,
    pub shot: String,
    pub take: String,
    pub offset: u64,
    /// The clip that placed the item, or `None` for story order.
    pub clip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileWarning {
    pub field: String,
    pub message: String,
}

/// A compiled sequence. Frames not covered by an item are black padding.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    pub fps: u32,
    pub frames: u64,
    pub items: Vec<CompiledItem>,
    pub warnings: Vec<CompileWarning>,
    panels: BTreeMap<(String, String), Vec<PanelAtTime>>,
}

#[derive(Clone, Debug, PartialEq)]
struct PanelAtTime {
    time: f64,
    id: String,
}

/// The shot, take, offset, and panel visible at a sampled frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample<'a> {
    pub shot: &'a str,
    pub take: &'a str,
    pub offset: u64,
    pub panel: Option<&'a str>,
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
    preflight_story(project)?;
    let context = CompileContext::new(project);
    let mut sequence = Sequence::empty();
    for scene in &project.scenes {
        for shot in &scene.shots {
            append_sequence(
                project,
                &mut sequence,
                shot_sequence(project, &shot.id, None)?,
                "story",
            )?;
        }
    }
    Ok(context.finish(sequence))
}

/// Compiles a named cut, expanding nested cuts in place.
pub fn compile_cut(project: &Project, cut: &str) -> Result<Compiled, CompileError> {
    preflight_cut(project, cut)?;
    let mut context = CompileContext::new(project);
    let sequence = cut_sequence(project, &mut context, cut)?;
    Ok(context.finish(sequence))
}

#[derive(Clone, Debug)]
struct PreflightClip {
    output_start: u64,
    content_end: u64,
    input_start: u64,
    source: PreflightSource,
}

#[derive(Clone, Debug)]
enum PreflightSource {
    Shot { duration: u64 },
    Cut { index: usize, duration: u64 },
    Missing,
}

impl PreflightSource {
    fn duration(&self) -> u64 {
        match self {
            Self::Shot { duration } | Self::Cut { duration, .. } => *duration,
            Self::Missing => 0,
        }
    }
}

#[derive(Clone, Debug)]
struct PreflightCut {
    height: usize,
    duration: u64,
    items: usize,
    clips: Vec<PreflightClip>,
}

/// Establishes every structural compile limit before materializing one sequence item.
/// The graph walk is deliberately iterative: invalid input must not consume the test
/// thread's stack merely to report its nesting limit.
fn preflight_cut(project: &Project, root: &str) -> Result<(), CompileError> {
    let mut indices = HashMap::new();
    for (index, cut) in project.cuts.iter().enumerate() {
        indices.entry(cut.id.as_str()).or_insert(index);
    }
    let Some(&root_index) = indices.get(root) else {
        return Err(CompileError::UnknownCut { cut: root.into() });
    };

    let order = cut_postorder(project, root_index, &indices)?;
    let mut heights = vec![0usize; project.cuts.len()];
    for &index in &order {
        let mut height = 1usize;
        for clip in &project.cuts[index].clips {
            if let ClipSource::Cut(source) = &clip.source
                && let Some(&child) = indices.get(source.cut.as_str())
            {
                height = height.max(heights[child].saturating_add(1));
            }
        }
        heights[index] = height;
    }
    if heights[root_index] > MAX_CUT_NESTING {
        return Err(nesting_limit());
    }

    let mut cuts: Vec<Option<PreflightCut>> = vec![None; project.cuts.len()];
    for &index in &order {
        let mut duration = 0u64;
        let mut items = 0usize;
        let mut clips = Vec::with_capacity(project.cuts[index].clips.len());
        for clip in &project.cuts[index].clips {
            let source = preflight_source(project, clip, &indices, &cuts)?;
            let source_duration = source.duration();
            let requested_end = clip.out_frame.unwrap_or(source_duration);
            let input_start = clip.in_frame.min(source_duration);
            let mut input_end = requested_end.min(source_duration);
            if requested_end < clip.in_frame {
                input_end = input_start;
            }
            let content_end = input_end - input_start;
            let output_duration = clip.slot.unwrap_or(content_end);
            let visible_end = content_end.min(output_duration);
            let clip_items =
                count_source_items(&cuts, &source, input_start, input_start + visible_end);
            items = saturating_item_add(items, clip_items);
            clips.push(PreflightClip {
                output_start: duration,
                content_end: visible_end,
                input_start,
                source,
            });
            duration = duration.saturating_add(output_duration);
        }
        cuts[index] = Some(PreflightCut {
            height: heights[index],
            duration,
            items,
            clips,
        });
    }

    let root_metrics = cuts[root_index]
        .as_ref()
        .expect("postorder always measures the root");
    debug_assert_eq!(root_metrics.height, heights[root_index]);
    if root_metrics.items > MAX_COMPILED_ITEMS {
        return Err(item_limit());
    }
    ensure_sequence_duration(project, root_metrics.duration, &format!("cut {root}"))
}

fn preflight_story(project: &Project) -> Result<(), CompileError> {
    let mut items = 0usize;
    let mut duration = 0u64;
    for shot in project.scenes.iter().flat_map(|scene| &scene.shots) {
        let take_exists = shot.takes.iter().any(|take| take.id == shot.selected_take);
        if !take_exists {
            continue;
        }
        let shot_duration = duration_to_frames(
            project,
            shot.duration,
            &format!("shot {}.duration", shot.id),
        )?;
        duration = duration.saturating_add(shot_duration);
        if shot_duration != 0 {
            items = saturating_item_add(items, 1);
        }
    }
    if items > MAX_COMPILED_ITEMS {
        return Err(item_limit());
    }
    ensure_sequence_duration(project, duration, "story")
}

fn cut_postorder(
    project: &Project,
    root: usize,
    indices: &HashMap<&str, usize>,
) -> Result<Vec<usize>, CompileError> {
    #[derive(Clone, Copy)]
    struct Frame {
        cut: usize,
        next_clip: usize,
    }

    let mut states = vec![0u8; project.cuts.len()];
    let mut stack = vec![Frame {
        cut: root,
        next_clip: 0,
    }];
    let mut active = vec![root];
    let mut positions = HashMap::new();
    positions.insert(root, 0usize);
    let mut order = Vec::new();
    states[root] = 1;

    while let Some(frame) = stack.last_mut() {
        let cut = &project.cuts[frame.cut];
        if frame.next_clip == cut.clips.len() {
            let finished = frame.cut;
            stack.pop();
            active.pop();
            positions.remove(&finished);
            states[finished] = 2;
            order.push(finished);
            continue;
        }
        let clip = &cut.clips[frame.next_clip];
        frame.next_clip += 1;
        let ClipSource::Cut(source) = &clip.source else {
            continue;
        };
        let Some(&child) = indices.get(source.cut.as_str()) else {
            continue;
        };
        match states[child] {
            0 => {
                states[child] = 1;
                positions.insert(child, active.len());
                active.push(child);
                stack.push(Frame {
                    cut: child,
                    next_clip: 0,
                });
            }
            1 => {
                let start = positions[&child];
                let mut cuts = active[start..]
                    .iter()
                    .map(|index| project.cuts[*index].id.clone())
                    .collect::<Vec<_>>();
                cuts.push(project.cuts[child].id.clone());
                return Err(CompileError::Cycle { cuts });
            }
            2 => {}
            _ => unreachable!("cut visit state is one of three values"),
        }
    }
    Ok(order)
}

fn preflight_source(
    project: &Project,
    clip: &Clip,
    indices: &HashMap<&str, usize>,
    cuts: &[Option<PreflightCut>],
) -> Result<PreflightSource, CompileError> {
    match &clip.source {
        ClipSource::Shot(source) => {
            let Some(shot) = project
                .scenes
                .iter()
                .flat_map(|scene| &scene.shots)
                .find(|shot| shot.id == source.shot)
            else {
                return Ok(PreflightSource::Missing);
            };
            let take = source.take.as_deref().unwrap_or(&shot.selected_take);
            if !shot.takes.iter().any(|candidate| candidate.id == take) {
                return Ok(PreflightSource::Missing);
            }
            Ok(PreflightSource::Shot {
                duration: duration_to_frames(
                    project,
                    shot.duration,
                    &format!("shot {}.duration", shot.id),
                )?,
            })
        }
        ClipSource::Cut(source) => {
            let Some(&index) = indices.get(source.cut.as_str()) else {
                return Ok(PreflightSource::Missing);
            };
            let cut = cuts[index]
                .as_ref()
                .expect("postorder measures nested cuts before their parent");
            Ok(PreflightSource::Cut {
                index,
                duration: cut.duration,
            })
        }
    }
}

fn count_source_items(
    cuts: &[Option<PreflightCut>],
    source: &PreflightSource,
    start: u64,
    end: u64,
) -> usize {
    if start >= end {
        return 0;
    }
    match source {
        PreflightSource::Shot { duration } => usize::from(start < *duration),
        PreflightSource::Cut { index, .. } => count_cut_items(cuts, *index, start, end),
        PreflightSource::Missing => 0,
    }
}

fn count_cut_items(cuts: &[Option<PreflightCut>], index: usize, start: u64, end: u64) -> usize {
    let cut = cuts[index]
        .as_ref()
        .expect("nested cut metrics were computed in postorder");
    let mut items = 0usize;
    for clip in &cut.clips {
        if clip.output_start >= end {
            break;
        }
        let output_end = clip.output_start.saturating_add(clip.content_end);
        let overlap_start = start.max(clip.output_start);
        let overlap_end = end.min(output_end);
        if overlap_start >= overlap_end {
            continue;
        }
        let source_start = clip.input_start + (overlap_start - clip.output_start);
        let source_end = clip.input_start + (overlap_end - clip.output_start);
        items = saturating_item_add(
            items,
            count_source_items(cuts, &clip.source, source_start, source_end),
        );
        if items > MAX_COMPILED_ITEMS {
            break;
        }
    }
    items
}

fn saturating_item_add(current: usize, addition: usize) -> usize {
    current
        .saturating_add(addition)
        .min(MAX_COMPILED_ITEMS.saturating_add(1))
}

fn nesting_limit() -> CompileError {
    CompileError::Limit {
        field: "nesting depth".into(),
        message: format!("cut nesting depth may not exceed {MAX_CUT_NESTING}"),
    }
}

fn item_limit() -> CompileError {
    CompileError::Limit {
        field: "compiled items".into(),
        message: format!("a sequence may not exceed {MAX_COMPILED_ITEMS} compiled items"),
    }
}

/// Compiles the active cut, or story order when no cut is active.
pub fn compile_active(project: &Project) -> Result<Compiled, CompileError> {
    match &project.active_cut {
        Some(cut) => compile_cut(project, cut),
        None => compile_story(project),
    }
}

/// Returns `None` for black padding or the end of a sequence.
pub fn sample(compiled: &Compiled, frame: u64) -> Option<Sample<'_>> {
    compiled.items.iter().find_map(|item| {
        (item.start <= frame && frame < item.end).then(|| {
            let offset = item.offset + (frame - item.start);
            let seconds = offset as f64 / f64::from(compiled.fps);
            let panel = compiled
                .panels
                .get(&(item.shot.clone(), item.take.clone()))
                .and_then(|panels| panels.iter().rev().find(|panel| panel.time <= seconds))
                .map(|panel| panel.id.as_str());
            Sample {
                shot: &item.shot,
                take: &item.take,
                offset,
                panel,
            }
        })
    })
}

#[derive(Clone, Debug)]
struct Sequence {
    duration: u64,
    items: Vec<CompiledItem>,
}
impl Sequence {
    fn empty() -> Self {
        Self {
            duration: 0,
            items: Vec::new(),
        }
    }
}

struct CompileContext {
    cache: HashMap<String, Sequence>,
    clipped_cache: HashMap<CutClipKey, PreparedSequence>,
    warnings: Vec<CompileWarning>,
    warning_keys: HashSet<(String, String)>,
    suppressed_warnings: usize,
    panels: BTreeMap<(String, String), Vec<PanelAtTime>>,
    fps: u32,
}

impl CompileContext {
    fn new(project: &Project) -> Self {
        let mut panels = BTreeMap::new();
        for scene in &project.scenes {
            for shot in &scene.shots {
                for take in &shot.takes {
                    panels.insert(
                        (shot.id.clone(), take.id.clone()),
                        take.panels
                            .iter()
                            .map(|panel| PanelAtTime {
                                time: panel.time,
                                id: panel.id.clone(),
                            })
                            .collect(),
                    );
                }
            }
        }
        Self {
            cache: HashMap::new(),
            clipped_cache: HashMap::new(),
            warnings: Vec::new(),
            warning_keys: HashSet::new(),
            suppressed_warnings: 0,
            panels,
            fps: project.fps,
        }
    }

    fn warn(&mut self, field: String, message: impl Into<String>) {
        let message = message.into();
        if !self.warning_keys.insert((field.clone(), message.clone())) {
            return;
        }
        if self.warnings.len() < MAX_COMPILE_WARNINGS {
            self.warnings.push(CompileWarning { field, message });
        } else {
            self.suppressed_warnings += 1;
        }
    }

    fn finish(mut self, sequence: Sequence) -> Compiled {
        if self.suppressed_warnings != 0 {
            self.warnings.push(CompileWarning {
                field: "compile.warnings".into(),
                message: format!(
                    "{} additional compile warnings were suppressed",
                    self.suppressed_warnings
                ),
            });
        }
        Compiled {
            fps: self.fps,
            frames: sequence.duration,
            items: sequence.items,
            warnings: self.warnings,
            panels: self.panels,
        }
    }
}

#[derive(Clone, Debug)]
struct PreparedSequence {
    source_duration: u64,
    sequence: Sequence,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct CutClipKey {
    cut: String,
    in_frame: u64,
    out_frame: Option<u64>,
    slot: Option<u64>,
}

fn cut_sequence(
    project: &Project,
    context: &mut CompileContext,
    cut_id: &str,
) -> Result<Sequence, CompileError> {
    if let Some(sequence) = context.cache.get(cut_id) {
        return Ok(sequence.clone());
    }
    let cut = project
        .cuts
        .iter()
        .find(|candidate| candidate.id == cut_id)
        .ok_or_else(|| CompileError::UnknownCut { cut: cut_id.into() })?;
    let result = (|| {
        let mut sequence = Sequence::empty();
        for clip in &cut.clips {
            let source = clip_sequence(project, context, clip)?;
            append_sequence(project, &mut sequence, source, &format!("cut {cut_id}"))?;
        }
        Ok(sequence)
    })();
    if let Ok(sequence) = &result {
        context.cache.insert(cut_id.into(), sequence.clone());
    }
    result
}

fn clip_sequence(
    project: &Project,
    context: &mut CompileContext,
    clip: &Clip,
) -> Result<Sequence, CompileError> {
    let mut source = match &clip.source {
        ClipSource::Shot(source) => prepare_clip(
            project,
            context,
            shot_sequence(project, &source.shot, source.take.as_deref())?,
            clip,
        )?,
        ClipSource::Cut(source) => prepare_cut_clip(project, context, source, clip)?,
    };
    for item in &mut source.items {
        item.clip = Some(clip.id.clone());
    }
    Ok(source)
}

fn prepare_cut_clip(
    project: &Project,
    context: &mut CompileContext,
    source: &crate::CutSource,
    clip: &Clip,
) -> Result<Sequence, CompileError> {
    let key = CutClipKey {
        cut: source.cut.clone(),
        in_frame: clip.in_frame,
        out_frame: clip.out_frame,
        slot: clip.slot,
    };
    if let Some(prepared) = context.clipped_cache.get(&key).cloned() {
        warn_clip_adjustments(context, clip, prepared.source_duration);
        return Ok(prepared.sequence.clone());
    }
    let source = cut_sequence(project, context, &source.cut)?;
    let source_duration = source.duration;
    let sequence = prepare_clip(project, context, source, clip)?;
    context.clipped_cache.insert(
        key,
        PreparedSequence {
            source_duration,
            sequence: sequence.clone(),
        },
    );
    Ok(sequence)
}

fn prepare_clip(
    project: &Project,
    context: &mut CompileContext,
    source: Sequence,
    clip: &Clip,
) -> Result<Sequence, CompileError> {
    warn_clip_adjustments(context, clip, source.duration);
    let mut sequence = trim_sequence(source, clip)?;
    slot_sequence(project, &mut sequence, clip)?;
    Ok(sequence)
}

fn warn_clip_adjustments(context: &mut CompileContext, clip: &Clip, source_duration: u64) {
    let requested_end = clip.out_frame.unwrap_or(source_duration);
    if clip.in_frame > source_duration {
        context.warn(
            format!("clip {}.in", clip.id),
            "in is beyond the source; the clip has no source frames",
        );
    }
    if requested_end > source_duration {
        context.warn(
            format!("clip {}.out", clip.id),
            "out is beyond the source and was clipped",
        );
    }
    if requested_end < clip.in_frame {
        context.warn(
            format!("clip {}.out", clip.id),
            "out precedes in; the clip has no source frames",
        );
    }
    if let Some(slot) = clip.slot {
        if slot < source_duration {
            context.warn(format!("clip {}.slot", clip.id), "slot cuts source content");
        } else if slot > source_duration {
            context.warn(
                format!("clip {}.slot", clip.id),
                "slot pads remaining frames with black",
            );
        }
    }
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
                clip: None,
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
    if requested_end < clip.in_frame {
        end = start;
    }
    let mut trimmed = Sequence::empty();
    for item in source.items.drain(..) {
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
                clip: item.clip,
            },
        )?;
    }
    trimmed.duration = end - start;
    Ok(trimmed)
}

fn slot_sequence(
    project: &Project,
    source: &mut Sequence,
    clip: &Clip,
) -> Result<(), CompileError> {
    let Some(slot) = clip.slot else {
        return Ok(());
    };
    ensure_sequence_duration(project, slot, &format!("clip {}.slot", clip.id))?;
    if slot < source.duration {
        for item in &mut source.items {
            item.end = item.end.min(slot);
        }
        source.items.retain(|item| item.start < item.end);
    }
    source.duration = slot;
    Ok(())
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
    Ok(())
}

fn push_item(items: &mut Vec<CompiledItem>, item: CompiledItem) -> Result<(), CompileError> {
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
