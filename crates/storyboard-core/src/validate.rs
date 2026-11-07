use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::{
    Author, CompileError, Cut, Layer, LayerKind, MAX_FONT_SIZE, MAX_LAYER_GEOMETRY, Pin, Project,
    Source, StickyKind, compile::compile_cut_with_memo, is_safe_media_path, is_valid_id,
    parse_color,
};

const MAX_DIMENSION: u32 = 8192;
const MAX_SCENES: usize = 200;
const MAX_CUTS: usize = 100;
const MAX_TAKES_PER_SCENE: usize = 100;
const MAX_ITEMS_PER_CUT: usize = 1000;
const MAX_DURATION_SECONDS: f64 = 3600.0;
pub(crate) const MAX_CUT_FRAMES_MULTIPLIER: u64 = 36_000;
const MAX_TEXT_CHARS: usize = 20_000;
const MAX_POSITION: f64 = 100_000.0;
pub const MAX_CUT_DEPTH: usize = 20;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Issue {
    pub path: String,
    pub message: String,
}

/// Validates every document-wide invariant before a storyboard is written.
pub fn validate(project: &Project) -> Result<(), Vec<Issue>> {
    let mut issues = Vec::new();
    macro_rules! fail {
        ($path:expr, $message:expr $(,)?) => {
            issues.push(Issue {
                path: ($path).into(),
                message: ($message).into(),
            });
        };
    }

    if project.schema != crate::SCHEMA {
        fail!("schema", "schema must be storyboard/v1");
    }
    if !matches!(project.fps, 24 | 25 | 30 | 60) {
        fail!("fps", "fps must be 24, 25, 30, or 60");
    }
    if !(1..=MAX_DIMENSION).contains(&project.format.width)
        || !(1..=MAX_DIMENSION).contains(&project.format.height)
    {
        fail!("format", "format dimensions must be between 1 and 8192");
    }
    if project.scenes.is_empty() || project.scenes.len() > MAX_SCENES {
        fail!("scenes", "projects require between 1 and 200 scenes");
    }
    if project.cuts.is_empty() || project.cuts.len() > MAX_CUTS {
        fail!("cuts", "projects require between 1 and 100 cuts");
    }

    let mut scenes = HashMap::new();
    for (scene_index, scene) in project.scenes.iter().enumerate() {
        let path = format!("scenes/{scene_index}");
        if !is_valid_id(&scene.id) || scenes.insert(scene.id.as_str(), scene).is_some() {
            fail!(path.clone(), "scene id must be unique and valid");
        }
        if scene.takes.is_empty() || scene.takes.len() > MAX_TAKES_PER_SCENE {
            fail!(path.clone(), "scenes require between 1 and 100 takes");
        }

        let mut take_ids = HashSet::new();
        for (take_index, take) in scene.takes.iter().enumerate() {
            let take_path = format!("{path}/takes/{take_index}");
            if !is_valid_id(&take.id) || !take_ids.insert(&take.id) {
                fail!(
                    take_path.clone(),
                    "take id must be unique and valid within its scene"
                );
            }
            if take.name.len() > 200 {
                fail!(
                    take_path.clone(),
                    "take names may not exceed 200 characters"
                );
            }
            if !take.body.duration.is_finite()
                || take.body.duration <= 0.0
                || take.body.duration > MAX_DURATION_SECONDS
            {
                fail!(
                    take_path.clone(),
                    "take duration must be between zero and one hour"
                );
            }
            if take.body.keyframes.is_empty() {
                fail!(take_path.clone(), "takes require at least one keyframe");
            }
            for (field, value) in [
                ("voice", &take.body.text.voice),
                ("action", &take.body.text.action),
                ("production", &take.body.text.production),
                ("target", &take.body.text.target),
                ("continuity", &take.body.text.continuity),
                ("speaker", &take.body.text.speaker),
                ("persona", &take.body.text.persona),
                ("status", &take.body.text.status),
            ] {
                if exceeds_text_limit(value) {
                    fail!(
                        format!("{take_path}/body/text/{field}"),
                        "text may not exceed 20000 characters"
                    );
                }
            }

            let mut keyframe_ids = HashSet::new();
            for (keyframe_index, keyframe) in take.body.keyframes.iter().enumerate() {
                let keyframe_path = format!("{take_path}/keyframes/{keyframe_index}");
                if !is_valid_id(&keyframe.id) || !keyframe_ids.insert(&keyframe.id) {
                    fail!(
                        keyframe_path.clone(),
                        "keyframe id must be unique and valid within its take",
                    );
                }
                if !keyframe.time.is_finite()
                    || keyframe.time < 0.0
                    || keyframe.time > take.body.duration
                {
                    fail!(
                        keyframe_path.clone(),
                        "keyframe time must be within its take"
                    );
                }
                if !is_safe_style(&keyframe.background) {
                    fail!(
                        keyframe_path.clone(),
                        "keyframe background contains unsafe CSS"
                    );
                }
                if parse_color(&keyframe.background).is_none() {
                    fail!(
                        keyframe_path.clone(),
                        "keyframe background must be a supported color"
                    );
                }
                if exceeds_text_limit(&keyframe.title) {
                    fail!(
                        keyframe_path.clone(),
                        "text may not exceed 20000 characters"
                    );
                }
                if exceeds_text_limit(&keyframe.direction) {
                    fail!(
                        keyframe_path.clone(),
                        "text may not exceed 20000 characters"
                    );
                }

                let mut layer_ids = HashSet::new();
                for (layer_index, layer) in keyframe.layers.iter().enumerate() {
                    let layer_path = format!("{keyframe_path}/layers/{layer_index}");
                    validate_layer(layer, &layer_path, &mut issues);
                    if !is_valid_id(&layer.id) || !layer_ids.insert(&layer.id) {
                        fail!(
                            layer_path,
                            "layer id must be unique and valid within its keyframe"
                        );
                    }
                }
                for (stroke_index, stroke) in keyframe.strokes.iter().enumerate() {
                    if stroke
                        .points
                        .iter()
                        .any(|point| !point[0].is_finite() || !point[1].is_finite())
                    {
                        fail!(
                            format!("{keyframe_path}/strokes/{stroke_index}"),
                            "stroke points must be finite",
                        );
                    }
                }
            }
        }
    }

    let mut layout_ids: HashSet<&str> = scenes.keys().copied().collect();
    let mut cuts = HashMap::new();
    for (cut_index, cut) in project.cuts.iter().enumerate() {
        let path = format!("cuts/{cut_index}");
        if !is_valid_id(&cut.id) || cuts.insert(cut.id.as_str(), cut).is_some() {
            fail!(path.clone(), "cut id must be unique and valid");
        }
        if !layout_ids.insert(&cut.id) {
            fail!(path, "scene, cut, and sticky ids must be globally unique");
        }
    }

    let mut occurrence_ids = HashSet::new();
    for (cut_index, cut) in project.cuts.iter().enumerate() {
        let path = format!("cuts/{cut_index}");
        if cut.items.len() > MAX_ITEMS_PER_CUT {
            fail!(path.clone(), "cuts may not contain more than 1000 items");
        }
        for (item_index, item) in cut.items.iter().enumerate() {
            let item_path = format!("cuts/{}/items/{item_index}", cut.id);
            if !is_valid_id(&item.id) || !occurrence_ids.insert(&item.id) {
                fail!(
                    item_path.clone(),
                    "occurrence id must be globally unique and valid"
                );
            }
            if matches!(item.out_frame, Some(out_frame) if out_frame <= item.in_frame) {
                fail!(item_path.clone(), "out_frame must be after in_frame");
            }
            if item.slot_frames == 0
                || item.slot_frames > u64::from(project.fps) * MAX_CUT_FRAMES_MULTIPLIER
            {
                fail!(
                    item_path.clone(),
                    "slot_frames must be within the ten-hour limit"
                );
            }
            match &item.source {
                Source::Scene { scene_id, take_id } => {
                    let take_exists = scenes
                        .get(scene_id.as_str())
                        .is_some_and(|scene| scene.takes.iter().any(|take| take.id == *take_id));
                    if !take_exists {
                        fail!(item_path, "scene or take reference is missing");
                    }
                }
                Source::Cut { cut_id } => {
                    if !cuts.contains_key(cut_id.as_str()) {
                        fail!(item_path, "nested cut reference is missing");
                    }
                }
            }
        }
    }

    if !cuts.contains_key(project.root_cut.as_str()) {
        fail!("root_cut", "root cut reference is missing");
    }

    // The cut-count violation above is sufficient for oversized documents. Skipping the
    // recursive walk keeps validation itself bounded while reporting that violation.
    let issue_count_before_cut_graph = issues.len();
    if project.cuts.len() <= MAX_CUTS {
        validate_cut_graphs(&project.cuts, &cuts, &mut issues);
    }

    if project.cuts.len() <= MAX_CUTS && issues.len() == issue_count_before_cut_graph {
        let mut compile_memo = HashMap::new();
        for cut in &project.cuts {
            match compile_cut_with_memo(project, &cut.id, &mut compile_memo) {
                Ok(_) => {}
                Err(CompileError::TooLong) => {
                    fail!(
                        format!("cuts/{}", cut.id),
                        "compiled cut exceeds the ten-hour limit"
                    );
                }
                Err(CompileError::TooManySegments) => {
                    fail!(
                        format!("cuts/{}", cut.id),
                        "compiled cut exceeds 10000 segments"
                    );
                }
                Err(CompileError::TrimExceedsSource(occurrence_id)) => {
                    fail!(
                        format!("cuts/{}", cut.id),
                        format!("compiled cut trim exceeds source at {occurrence_id}")
                    );
                }
                // Graph validation already reports cycles before compilation.
                Err(CompileError::Cycle) => {}
                // Reference validation already reports these at their occurrence paths.
                Err(CompileError::MissingCut(_)) | Err(CompileError::MissingTake(_)) => {}
            }
        }
    }

    for (sticky_index, sticky) in project.stickies.iter().enumerate() {
        let path = format!("stickies/{}", sticky.id);
        if !is_valid_id(&sticky.id)
            || project
                .stickies
                .iter()
                .take(sticky_index)
                .any(|other| other.id == sticky.id)
        {
            fail!(path.clone(), "sticky id must be unique and valid");
        }
        if !layout_ids.insert(&sticky.id) {
            fail!(
                path.clone(),
                "scene, cut, and sticky ids must be globally unique"
            );
        }
        if !is_valid_rect(sticky.x, sticky.y, sticky.width, sticky.height) {
            fail!(
                path.clone(),
                "sticky geometry must be finite with positive size"
            );
        }
        if sticky.x.abs() > MAX_POSITION || sticky.y.abs() > MAX_POSITION {
            fail!(path.clone(), "sticky position must be within 100000");
        }
        if exceeds_text_limit(&sticky.text) {
            fail!(path.clone(), "text may not exceed 20000 characters");
        }
        if !is_safe_style(&sticky.color) {
            fail!(path.clone(), "sticky color contains unsafe CSS");
        }
        if parse_color(&sticky.color).is_none() {
            fail!(path.clone(), "sticky color must be a supported color");
        }
        if !is_rfc3339(&sticky.created) {
            fail!(path.clone(), "sticky created must be RFC 3339");
        }
        if let Err(message) = validate_author(&sticky.author) {
            fail!(path.clone(), message);
        }
        if matches!(sticky.kind, StickyKind::Todo | StickyKind::Question) && sticky.text.is_empty()
        {
            fail!(path.clone(), "todo and question stickies require text");
        }
        validate_pin(&sticky.pinned_to, &path, &scenes, &cuts, &mut issues);
    }

    for (id, position) in &project.layout.positions {
        if !is_valid_id(id)
            || !position.x.is_finite()
            || !position.y.is_finite()
            || position.x.abs() > MAX_POSITION
            || position.y.abs() > MAX_POSITION
        {
            fail!(
                format!("layout/positions/{id}"),
                "layout position is invalid"
            );
        }
    }
    let viewport = &project.layout.viewport;
    if !viewport.x.is_finite()
        || !viewport.y.is_finite()
        || !viewport.zoom.is_finite()
        || !(0.2..=2.0).contains(&viewport.zoom)
    {
        fail!(
            "layout/viewport",
            "viewport must be finite with zoom from 0.2 to 2"
        );
    }

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

fn validate_layer(layer: &Layer, path: &str, issues: &mut Vec<Issue>) {
    if !is_valid_rect(layer.x, layer.y, layer.width, layer.height) {
        add_issue(
            issues,
            path,
            "layer geometry must be finite with positive size",
        );
    }
    if [layer.x, layer.y, layer.width, layer.height]
        .into_iter()
        .any(|value| value.abs() > MAX_LAYER_GEOMETRY)
    {
        add_issue(issues, path, "layer geometry must be within 1000000");
    }
    if !layer.opacity.is_finite() || !(0.0..=1.0).contains(&layer.opacity) {
        add_issue(issues, path, "layer opacity must be from 0 to 1");
    }
    if exceeds_text_limit(&layer.label) {
        add_issue(issues, path, "text may not exceed 20000 characters");
    }
    match &layer.kind {
        LayerKind::Image { src, .. } => {
            if !is_safe_media_path(src) {
                add_issue(issues, path, "layer source must be project-contained media");
            }
        }
        LayerKind::Text {
            text,
            font_size,
            weight,
            align,
            color,
            ..
        } => {
            if !font_size.is_finite() || *font_size <= 0.0 {
                add_issue(issues, path, "text font_size must be finite and positive");
            } else if *font_size > MAX_FONT_SIZE {
                add_issue(issues, path, "text font_size must be no more than 4096");
            }
            if exceeds_text_limit(text) {
                add_issue(issues, path, "text may not exceed 20000 characters");
            }
            if !is_safe_style(weight) || !is_safe_style(align) || !is_safe_style(color) {
                add_issue(issues, path, "layer style contains unsafe CSS");
            }
            if parse_color(color).is_none() {
                add_issue(issues, path, "text color must be a supported color");
            }
        }
        LayerKind::Solid { fill } => {
            if !is_safe_style(fill) {
                add_issue(issues, path, "layer style contains unsafe CSS");
            }
            if parse_color(fill).is_none() {
                add_issue(issues, path, "solid fill must be a supported color");
            }
        }
        LayerKind::Box => {
            if layer
                .extra
                .get("type")
                .and_then(serde_json::Value::as_str)
                .is_none()
            {
                add_issue(issues, path, "box layers require a type");
            }
        }
    }
    for key in [
        "color",
        "fill",
        "fontWeight",
        "textAlign",
        "objectFit",
        "objectPosition",
    ] {
        let Some(value) = layer.extra.get(key) else {
            continue;
        };
        match value {
            serde_json::Value::String(value) if !is_safe_style(value) => {
                add_issue(issues, path, "layer style contains unsafe CSS");
            }
            serde_json::Value::String(value)
                if matches!(key, "color" | "fill") && parse_color(value).is_none() =>
            {
                add_issue(issues, path, "layer color must be a supported color");
            }
            serde_json::Value::String(_) => {}
            serde_json::Value::Number(_) if key == "fontWeight" => {}
            _ => add_issue(issues, path, "layer style must be a string"),
        }
    }
    if let Some(value) = layer.extra.get("src") {
        match value {
            serde_json::Value::String(value) if !is_safe_media_path(value) => {
                add_issue(issues, path, "layer source must be project-contained media");
            }
            serde_json::Value::String(_) => {}
            _ => add_issue(issues, path, "layer source must be a string"),
        }
    }
}

pub fn validate_author(author: &Author) -> Result<(), &'static str> {
    match author {
        Author::Human => Ok(()),
        Author::Agent { name } if !name.is_empty() && name.len() <= 200 => Ok(()),
        Author::Agent { .. } => Err("agent author name must be between 1 and 200 bytes"),
    }
}

fn is_valid_rect(x: f64, y: f64, width: f64, height: f64) -> bool {
    x.is_finite()
        && y.is_finite()
        && width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0
}

fn is_safe_style(value: &str) -> bool {
    if value.contains([';', '{', '}']) {
        return false;
    }
    let lowercase = value.to_ascii_lowercase();
    lowercase.match_indices("url").all(|(index, _)| {
        !lowercase[index + 3..]
            .trim_start_matches(char::is_whitespace)
            .starts_with('(')
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CutVisit {
    White,
    Gray,
    Black,
}

fn validate_cut_graphs<'a>(
    ordered_cuts: &'a [Cut],
    cuts: &HashMap<&'a str, &'a Cut>,
    issues: &mut Vec<Issue>,
) {
    let mut visits = HashMap::new();
    let mut max_depths = HashMap::new();
    let mut cycle_reports = HashSet::new();
    let mut depth_reports = HashSet::new();
    for cut in ordered_cuts {
        validate_cut_graph(
            cut.id.as_str(),
            cuts,
            &mut visits,
            &mut max_depths,
            &mut cycle_reports,
            &mut depth_reports,
            issues,
        );
    }
}

fn validate_cut_graph<'a>(
    cut_id: &'a str,
    cuts: &HashMap<&'a str, &'a Cut>,
    visits: &mut HashMap<&'a str, CutVisit>,
    max_depths: &mut HashMap<&'a str, usize>,
    cycle_reports: &mut HashSet<&'a str>,
    depth_reports: &mut HashSet<&'a str>,
    issues: &mut Vec<Issue>,
) {
    match visits.get(cut_id).copied().unwrap_or(CutVisit::White) {
        CutVisit::Black => return,
        CutVisit::Gray => return,
        CutVisit::White => {}
    }

    visits.insert(cut_id, CutVisit::Gray);
    let Some(cut) = cuts.get(cut_id) else {
        return;
    };
    let mut maximum_child_depth = 0;
    for item in &cut.items {
        let Source::Cut { cut_id: child_id } = &item.source else {
            continue;
        };
        let Some(child) = cuts.get(child_id.as_str()) else {
            continue;
        };
        match visits
            .get(child.id.as_str())
            .copied()
            .unwrap_or(CutVisit::White)
        {
            CutVisit::Gray => {
                if cycle_reports.insert(cut.id.as_str()) {
                    add_issue(
                        issues,
                        format!("cuts/{}", cut.id),
                        "cuts may not contain cycles",
                    );
                }
            }
            CutVisit::White => {
                validate_cut_graph(
                    child.id.as_str(),
                    cuts,
                    visits,
                    max_depths,
                    cycle_reports,
                    depth_reports,
                    issues,
                );
                maximum_child_depth = maximum_child_depth.max(
                    max_depths
                        .get(child.id.as_str())
                        .copied()
                        .unwrap_or_default(),
                );
            }
            CutVisit::Black => {
                maximum_child_depth = maximum_child_depth.max(
                    max_depths
                        .get(child.id.as_str())
                        .copied()
                        .unwrap_or_default(),
                );
            }
        }
    }
    let maximum_depth = maximum_child_depth + 1;
    max_depths.insert(cut_id, maximum_depth);
    visits.insert(cut_id, CutVisit::Black);
    if maximum_depth > MAX_CUT_DEPTH && depth_reports.insert(cut.id.as_str()) {
        add_issue(
            issues,
            format!("cuts/{}", cut.id),
            "cuts may not exceed 20 nesting levels",
        );
    }
}

fn validate_pin(
    pin: &Pin,
    path: &str,
    scenes: &HashMap<&str, &crate::Scene>,
    cuts: &HashMap<&str, &Cut>,
    issues: &mut Vec<Issue>,
) {
    let valid = match pin {
        Pin::None => true,
        Pin::Scene { id } => scenes.contains_key(id.as_str()),
        Pin::Occurrence { cut, id } => cuts
            .get(cut.as_str())
            .is_some_and(|entry| entry.items.iter().any(|item| item.id == *id)),
        Pin::Keyframe { scene, take, id } => scenes.get(scene.as_str()).is_some_and(|entry| {
            entry.takes.iter().any(|candidate| {
                candidate.id == *take
                    && candidate
                        .body
                        .keyframes
                        .iter()
                        .any(|keyframe| keyframe.id == *id)
            })
        }),
    };
    if !valid {
        add_issue(issues, path, "sticky pin reference is missing");
    }
}

fn add_issue(issues: &mut Vec<Issue>, path: impl Into<String>, message: impl Into<String>) {
    issues.push(Issue {
        path: path.into(),
        message: message.into(),
    });
}

fn exceeds_text_limit(value: &str) -> bool {
    value.chars().count() > MAX_TEXT_CHARS
}

fn is_rfc3339(value: &str) -> bool {
    OffsetDateTime::parse(value, &Rfc3339).is_ok()
}
