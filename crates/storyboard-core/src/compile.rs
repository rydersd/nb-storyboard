use std::{collections::HashMap, rc::Rc};

use crate::{
    MAX_CUT_DEPTH, Occurrence, Project, Source, Timing, validate::MAX_CUT_FRAMES_MULTIPLIER,
};

const MAX_COMPILED_SEGMENTS: usize = 10_000;
const MAX_WARNINGS: usize = 1_000;
const WARNINGS_OMITTED_SUFFIX: &str = " more warnings omitted";

#[derive(Clone, PartialEq, Debug)]
pub struct Segment {
    pub scene_id: String,
    pub take_id: String,
    pub start_frame: u64,
    pub end_frame: u64,
    pub source_in_frame: u64,
    pub occurrence_path: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ItemSpan {
    pub occurrence_id: String,
    pub start: u64,
    pub frames: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Compiled {
    pub segments: Vec<Segment>,
    pub items: Vec<ItemSpan>,
    pub total_frames: u64,
    pub warnings: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Sample {
    pub scene_id: String,
    pub take_id: String,
    pub local_time: f64,
    pub occurrence_path: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CompileError {
    TrimExceedsSource(String),
    Cycle,
    TooManySegments,
    TooLong,
    MissingCut(String),
    MissingTake(String),
}

pub fn frames_of(duration_seconds: f64, fps: u32) -> u64 {
    (duration_seconds * f64::from(fps)).ceil() as u64
}

pub fn compile_cut(project: &Project, cut_id: &str) -> Result<Compiled, CompileError> {
    let mut memo = HashMap::new();
    Ok((*compile_cut_with_memo(project, cut_id, &mut memo)?).clone())
}

pub(crate) fn compile_cut_with_memo(
    project: &Project,
    cut_id: &str,
    memo: &mut HashMap<String, Rc<Compiled>>,
) -> Result<Rc<Compiled>, CompileError> {
    let mut compiler = Compiler {
        project,
        memo,
        max_frames: u64::from(project.fps)
            .checked_mul(MAX_CUT_FRAMES_MULTIPLIER)
            .ok_or(CompileError::TooLong)?,
    };
    compiler.compile(cut_id, &[])
}

pub fn sample(project: &Project, frame: u64) -> Result<Option<Sample>, CompileError> {
    let compiled = compile_cut(project, &project.root_cut)?;
    Ok(compiled
        .segments
        .iter()
        .find(|segment| (segment.start_frame..segment.end_frame).contains(&frame))
        .map(|segment| Sample {
            scene_id: segment.scene_id.clone(),
            take_id: segment.take_id.clone(),
            local_time: (segment.source_in_frame + frame - segment.start_frame) as f64
                / f64::from(project.fps),
            occurrence_path: segment.occurrence_path.clone(),
        }))
}

struct Compiler<'project, 'memo> {
    project: &'project Project,
    memo: &'memo mut HashMap<String, Rc<Compiled>>,
    max_frames: u64,
}

impl Compiler<'_, '_> {
    fn compile(
        &mut self,
        cut_id: &str,
        ancestors: &[String],
    ) -> Result<Rc<Compiled>, CompileError> {
        if ancestors.iter().any(|ancestor| ancestor == cut_id) || ancestors.len() >= MAX_CUT_DEPTH {
            return Err(CompileError::Cycle);
        }
        if let Some(compiled) = self.memo.get(cut_id) {
            return Ok(compiled.clone());
        }

        let items = self
            .project
            .cuts
            .iter()
            .find(|cut| cut.id == cut_id)
            .map(|cut| cut.items.clone())
            .ok_or_else(|| CompileError::MissingCut(cut_id.into()))?;
        let mut segments = Vec::new();
        let mut compiled_items = Vec::with_capacity(items.len());
        let mut warnings = WarningAccumulator::default();
        let mut total_frames: u64 = 0;
        let mut next_ancestors = ancestors.to_vec();
        next_ancestors.push(cut_id.into());

        for occurrence in &items {
            let source = self.source(occurrence, &next_ancestors)?;
            let available = source.total_frames;
            let out = occurrence.out_frame.unwrap_or(available);
            if occurrence.in_frame >= available || out > available || out <= occurrence.in_frame {
                return Err(CompileError::TrimExceedsSource(occurrence.id.clone()));
            }
            let natural = out - occurrence.in_frame;
            let duration = match occurrence.timing {
                Timing::Ripple => natural,
                Timing::Locked => occurrence.slot_frames,
            };
            let next_cursor = total_frames
                .checked_add(duration)
                .ok_or(CompileError::TooLong)?;
            let clip_end = occurrence.in_frame + duration.min(natural);

            for segment in &source.segments {
                let start = segment.start_frame.max(occurrence.in_frame);
                let end = segment.end_frame.min(clip_end);
                if start >= end {
                    continue;
                }
                if segments.len() == MAX_COMPILED_SEGMENTS {
                    return Err(CompileError::TooManySegments);
                }
                let mut occurrence_path = Vec::with_capacity(segment.occurrence_path.len() + 1);
                occurrence_path.push(occurrence.id.clone());
                occurrence_path.extend(segment.occurrence_path.iter().cloned());
                segments.push(Segment {
                    scene_id: segment.scene_id.clone(),
                    take_id: segment.take_id.clone(),
                    start_frame: total_frames
                        .checked_add(start - occurrence.in_frame)
                        .ok_or(CompileError::TooLong)?,
                    end_frame: total_frames
                        .checked_add(end - occurrence.in_frame)
                        .ok_or(CompileError::TooLong)?,
                    source_in_frame: segment.source_in_frame + start - segment.start_frame,
                    occurrence_path,
                });
            }
            warnings.extend(&source.warnings);
            if matches!(occurrence.timing, Timing::Locked) {
                match duration.cmp(&natural) {
                    std::cmp::Ordering::Greater => warnings.push(format!(
                        "{}: {} frames of black/silence fill the locked slot.",
                        occurrence.id,
                        duration - natural
                    )),
                    std::cmp::Ordering::Less => warnings.push(format!(
                        "{}: {} source frames are trimmed by the locked slot.",
                        occurrence.id,
                        natural - duration
                    )),
                    std::cmp::Ordering::Equal => {}
                }
            }
            if next_cursor > self.max_frames {
                return Err(CompileError::TooLong);
            }
            compiled_items.push(ItemSpan {
                occurrence_id: occurrence.id.clone(),
                start: total_frames,
                frames: duration,
            });
            total_frames = next_cursor;
        }

        let compiled = Rc::new(Compiled {
            segments,
            items: compiled_items,
            total_frames,
            warnings: warnings.finish(),
        });
        self.memo.insert(cut_id.into(), compiled.clone());
        Ok(compiled)
    }

    fn source(
        &mut self,
        occurrence: &Occurrence,
        ancestors: &[String],
    ) -> Result<Rc<Compiled>, CompileError> {
        match &occurrence.source {
            Source::Cut { cut_id } => self.compile(cut_id, ancestors),
            Source::Scene { scene_id, take_id } => {
                let duration = self
                    .project
                    .scenes
                    .iter()
                    .find(|scene| scene.id == *scene_id)
                    .and_then(|scene| scene.takes.iter().find(|take| take.id == *take_id))
                    .map(|take| frames_of(take.body.duration, self.project.fps))
                    .ok_or_else(|| CompileError::MissingTake(take_id.clone()))?;
                Ok(Rc::new(Compiled {
                    segments: vec![Segment {
                        scene_id: scene_id.clone(),
                        take_id: take_id.clone(),
                        start_frame: 0,
                        end_frame: duration,
                        source_in_frame: 0,
                        occurrence_path: Vec::new(),
                    }],
                    items: Vec::new(),
                    total_frames: duration,
                    warnings: Vec::new(),
                }))
            }
        }
    }
}

#[derive(Default)]
struct WarningAccumulator {
    warnings: Vec<String>,
    omitted: u64,
}

impl WarningAccumulator {
    fn extend(&mut self, warnings: &[String]) {
        for warning in warnings {
            if let Some(omitted) = warning.strip_suffix(WARNINGS_OMITTED_SUFFIX) {
                self.omitted = self
                    .omitted
                    .saturating_add(omitted.parse::<u64>().unwrap_or(u64::MAX));
            } else if self.warnings.len() < MAX_WARNINGS {
                self.warnings.push(warning.clone());
            } else {
                self.omitted = self.omitted.saturating_add(1);
            }
        }
    }

    fn push(&mut self, warning: String) {
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(warning);
        } else {
            self.omitted = self.omitted.saturating_add(1);
        }
    }

    fn finish(mut self) -> Vec<String> {
        if self.omitted > 0 {
            self.warnings
                .push(format!("{}{}", self.omitted, WARNINGS_OMITTED_SUFFIX));
        }
        self.warnings
    }
}
