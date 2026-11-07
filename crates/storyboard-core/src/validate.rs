use std::collections::HashSet;

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{Author, ClipSource, Layer, Project, ids::is_valid_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub field: String,
    pub message: String,
    pub valid: Vec<String>,
}

impl ValidationIssue {
    fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
            valid: Vec::new(),
        }
    }

    fn options(field: impl Into<String>, message: impl Into<String>, valid: &[&str]) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
            valid: valid.iter().map(ToString::to_string).collect(),
        }
    }
}

/// Validates every static document rule at once. Cross-reference checks are deliberately
/// here as well, so later writers have one gate before they persist a document.
pub fn validate(project: &Project) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    if project.schema != "nb-storyboard/v1" {
        issues.push(ValidationIssue::options(
            "schema",
            "unsupported schema",
            &["nb-storyboard/v1"],
        ));
    }
    if ![24, 25, 30, 60].contains(&project.fps) {
        issues.push(ValidationIssue::options(
            "fps",
            "fps must be one of the supported frame rates",
            &["24", "25", "30", "60"],
        ));
    }
    limit(&mut issues, "scenes", project.scenes.len(), 500);
    dimension(&mut issues, "format.width", project.format.width);
    dimension(&mut issues, "format.height", project.format.height);

    let mut scene_ids = HashSet::new();
    let mut shot_ids = HashSet::new();
    let mut take_ids = HashSet::new();
    let mut panel_ids = HashSet::new();
    let mut layer_ids = HashSet::new();
    let mut cut_ids = HashSet::new();
    let mut clip_ids = HashSet::new();
    let mut sticky_ids = HashSet::new();

    for (scene_index, scene) in project.scenes.iter().enumerate() {
        let path = format!("scenes[{scene_index}]");
        id(
            &mut issues,
            &mut scene_ids,
            &format!("{path}.id"),
            &scene.id,
        );
        limit(
            &mut issues,
            format!("{path}.shots"),
            scene.shots.len(),
            2000,
        );
        for (shot_index, shot) in scene.shots.iter().enumerate() {
            let path = format!("{path}.shots[{shot_index}]");
            id(&mut issues, &mut shot_ids, &format!("{path}.id"), &shot.id);
            text(&mut issues, &format!("{path}.title"), &shot.title);
            text(&mut issues, &format!("{path}.action"), &shot.action);
            text(&mut issues, &format!("{path}.dialogue"), &shot.dialogue);
            text(&mut issues, &format!("{path}.speaker"), &shot.speaker);
            text(&mut issues, &format!("{path}.camera"), &shot.camera);
            text(&mut issues, &format!("{path}.notes"), &shot.notes);
            if !shot.duration.is_finite() || !(0.0..=3600.0).contains(&shot.duration) {
                issues.push(ValidationIssue::new(
                    format!("{path}.duration"),
                    "duration must be from 0 to 3600 seconds",
                ));
            }
            if !["draft", "review", "approved", "changes"].contains(&shot.status.as_str()) {
                issues.push(ValidationIssue::options(
                    format!("{path}.status"),
                    "invalid shot status",
                    &["draft", "review", "approved", "changes"],
                ));
            }
            limit(&mut issues, format!("{path}.takes"), shot.takes.len(), 100);
            if !shot.selected_take.is_empty()
                && !shot.takes.iter().any(|take| take.id == shot.selected_take)
            {
                issues.push(ValidationIssue::new(
                    format!("{path}.selected_take"),
                    "selected take does not belong to this shot",
                ));
            }
            paths(&mut issues, &format!("{path}.refs"), &shot.refs);
            for (take_index, take) in shot.takes.iter().enumerate() {
                let path = format!("{path}.takes[{take_index}]");
                id(&mut issues, &mut take_ids, &format!("{path}.id"), &take.id);
                text(&mut issues, &format!("{path}.name"), &take.name);
                paths(&mut issues, &format!("{path}.refs"), &take.refs);
                for (panel_index, panel) in take.panels.iter().enumerate() {
                    let path = format!("{path}.panels[{panel_index}]");
                    id(
                        &mut issues,
                        &mut panel_ids,
                        &format!("{path}.id"),
                        &panel.id,
                    );
                    text(&mut issues, &format!("{path}.title"), &panel.title);
                    text(&mut issues, &format!("{path}.direction"), &panel.direction);
                    color(
                        &mut issues,
                        &format!("{path}.background"),
                        &panel.background,
                    );
                    if !panel.time.is_finite() || panel.time < 0.0 || panel.time >= shot.duration {
                        issues.push(ValidationIssue::new(
                            format!("{path}.time"),
                            "panel time must be within the shot duration",
                        ));
                    }
                    for (layer_index, layer) in panel.layers.iter().enumerate() {
                        let path = format!("{path}.layers[{layer_index}]");
                        id(
                            &mut issues,
                            &mut layer_ids,
                            &format!("{path}.id"),
                            &layer.id,
                        );
                        validate_layer(&mut issues, &path, layer);
                    }
                    for (stroke_index, stroke) in panel.strokes.iter().enumerate() {
                        let path = format!("{path}.strokes[{stroke_index}]");
                        color(&mut issues, &format!("{path}.color"), &stroke.color);
                        geometry(&mut issues, &format!("{path}.width"), stroke.width);
                        for (point_index, point) in stroke.points.iter().enumerate() {
                            geometry(
                                &mut issues,
                                &format!("{path}.points[{point_index}][0]"),
                                point[0],
                            );
                            geometry(
                                &mut issues,
                                &format!("{path}.points[{point_index}][1]"),
                                point[1],
                            );
                        }
                    }
                }
            }
        }
    }

    limit(&mut issues, "cuts", project.cuts.len(), 100);
    for (cut_index, cut) in project.cuts.iter().enumerate() {
        let path = format!("cuts[{cut_index}]");
        id(&mut issues, &mut cut_ids, &format!("{path}.id"), &cut.id);
        text(&mut issues, &format!("{path}.name"), &cut.name);
        limit(&mut issues, format!("{path}.clips"), cut.clips.len(), 1000);
        for (clip_index, clip) in cut.clips.iter().enumerate() {
            let path = format!("{path}.clips[{clip_index}]");
            id(&mut issues, &mut clip_ids, &format!("{path}.id"), &clip.id);
            match &clip.source {
                ClipSource::Shot(source) => {
                    if !shot_ids.contains(&source.shot) {
                        issues.push(ValidationIssue::new(
                            format!("{path}.source.shot"),
                            "unknown shot",
                        ));
                    }
                    if let Some(take) = &source.take
                        && !take_ids.contains(take)
                    {
                        issues.push(ValidationIssue::new(
                            format!("{path}.source.shot.take"),
                            "unknown take",
                        ));
                    }
                }
                ClipSource::Cut(source)
                    if !cut_ids.contains(&source.cut)
                        && !project
                            .cuts
                            .iter()
                            .any(|candidate| candidate.id == source.cut) =>
                {
                    issues.push(ValidationIssue::new(
                        format!("{path}.source.cut"),
                        "unknown cut",
                    ));
                }
                ClipSource::Cut(_) => {}
            }
        }
    }
    if let Some(active_cut) = &project.active_cut
        && !project.cuts.iter().any(|cut| &cut.id == active_cut)
    {
        issues.push(ValidationIssue::new("active_cut", "unknown cut"));
    }

    for (sticky_index, sticky) in project.stickies.iter().enumerate() {
        let path = format!("stickies[{sticky_index}]");
        id(
            &mut issues,
            &mut sticky_ids,
            &format!("{path}.id"),
            &sticky.id,
        );
        text(&mut issues, &format!("{path}.text"), &sticky.text);
        if !["note", "todo", "question"].contains(&sticky.kind.as_str()) {
            issues.push(ValidationIssue::options(
                format!("{path}.kind"),
                "invalid sticky kind",
                &["note", "todo", "question"],
            ));
        }
        if let Author::Agent { agent } = &sticky.author
            && agent.name.len() > 200
        {
            issues.push(ValidationIssue::new(
                format!("{path}.author.agent.name"),
                "author name may not exceed 200 bytes",
            ));
        }
        if OffsetDateTime::parse(&sticky.created, &Rfc3339).is_err() {
            issues.push(ValidationIssue::new(
                format!("{path}.created"),
                "created must be an RFC 3339 UTC timestamp",
            ));
        }
        if !valid_pin(&sticky.pin.0) {
            issues.push(ValidationIssue::new(format!("{path}.pin"), "invalid pin"));
        }
    }
    for (id, position) in &project.layout.positions {
        if !is_valid_id(id) {
            issues.push(ValidationIssue::new(
                format!("layout.positions.{id}"),
                "invalid position id",
            ));
        }
        geometry(&mut issues, &format!("layout.positions.{id}.x"), position.x);
        geometry(&mut issues, &format!("layout.positions.{id}.y"), position.y);
    }
    issues
}

fn limit(
    issues: &mut Vec<ValidationIssue>,
    field: impl Into<String>,
    length: usize,
    maximum: usize,
) {
    if length > maximum {
        issues.push(ValidationIssue::new(
            field,
            format!("at most {maximum} items are allowed"),
        ));
    }
}
fn dimension(issues: &mut Vec<ValidationIssue>, field: &str, value: u32) {
    if !(1..=8192).contains(&value) {
        issues.push(ValidationIssue::new(
            field,
            "format dimensions must be from 1 to 8192",
        ));
    }
}
fn id(issues: &mut Vec<ValidationIssue>, seen: &mut HashSet<String>, field: &str, value: &str) {
    if !is_valid_id(value) {
        issues.push(ValidationIssue::new(
            field,
            "id must be 1 to 160 ASCII letters, digits, '_', '.' or '-' and not reserved",
        ));
    }
    if !seen.insert(value.into()) {
        issues.push(ValidationIssue::new(
            field,
            "id must be unique within its kind",
        ));
    }
}
fn text(issues: &mut Vec<ValidationIssue>, field: &str, value: &str) {
    if value.len() > 20_000 {
        issues.push(ValidationIssue::new(
            field,
            "text may not exceed 20000 characters",
        ));
    }
}
fn paths(issues: &mut Vec<ValidationIssue>, field: &str, values: &[String]) {
    for (index, value) in values.iter().enumerate() {
        if !valid_path(value) {
            issues.push(ValidationIssue::new(format!("{field}[{index}]"), "path must be relative, 1 to 1000 characters, without ':', '\\', controls, or '..' segments"));
        }
    }
}
fn valid_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1000
        && !value.starts_with('/')
        && !value.contains(':')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
        && !value.split('/').any(|segment| segment == "..")
}
fn geometry(issues: &mut Vec<ValidationIssue>, field: &str, value: f64) {
    if !value.is_finite() || value.abs() > 1_000_000.0 {
        issues.push(ValidationIssue::new(
            field,
            "geometry must be finite and within 1000000",
        ));
    }
}
fn color(issues: &mut Vec<ValidationIssue>, field: &str, value: &str) {
    if !value.is_empty() && !is_css_color(value) {
        issues.push(ValidationIssue::new(
            field,
            "color must parse as a CSS color",
        ));
    }
}
fn is_css_color(value: &str) -> bool {
    value.parse::<csscolorparser::Color>().is_ok()
}
fn validate_layer(issues: &mut Vec<ValidationIssue>, path: &str, layer: &Layer) {
    if !["image", "text", "solid", "box"].contains(&layer.layer_type.as_str()) {
        issues.push(ValidationIssue::options(
            format!("{path}.type"),
            "invalid layer type",
            &["image", "text", "solid", "box"],
        ));
    }
    for (name, value) in [
        ("x", layer.x),
        ("y", layer.y),
        ("width", layer.width),
        ("height", layer.height),
        ("opacity", layer.opacity),
    ] {
        geometry(issues, &format!("{path}.{name}"), value);
    }
    text(issues, &format!("{path}.label"), &layer.label);
    if let Some(src) = &layer.src
        && !valid_path(src)
    {
        issues.push(ValidationIssue::new(
            format!("{path}.src"),
            "invalid source path",
        ));
    }
    if let Some(fit) = &layer.fit
        && !["contain", "cover", "fill"].contains(&fit.as_str())
    {
        issues.push(ValidationIssue::options(
            format!("{path}.fit"),
            "invalid image fit",
            &["contain", "cover", "fill"],
        ));
    }
    if let Some(text_value) = &layer.text {
        text(issues, &format!("{path}.text"), text_value);
    }
    if let Some(size) = layer.font_size
        && (!size.is_finite() || !(0.0..=4096.0).contains(&size))
    {
        issues.push(ValidationIssue::new(
            format!("{path}.font_size"),
            "font size must be from 0 to 4096",
        ));
    }
    if let Some(weight) = &layer.weight
        && !["regular", "bold"].contains(&weight.as_str())
    {
        issues.push(ValidationIssue::options(
            format!("{path}.weight"),
            "invalid text weight",
            &["regular", "bold"],
        ));
    }
    if let Some(align) = &layer.align
        && !["left", "center", "right"].contains(&align.as_str())
    {
        issues.push(ValidationIssue::options(
            format!("{path}.align"),
            "invalid text alignment",
            &["left", "center", "right"],
        ));
    }
    if let Some(color_value) = &layer.color {
        color(issues, &format!("{path}.color"), color_value);
    }
    if let Some(fill) = &layer.fill {
        color(issues, &format!("{path}.fill"), fill);
    }
}
fn valid_pin(value: &str) -> bool {
    if value == "none" {
        return true;
    }
    let Some((kind, rest)) = value.split_once(':') else {
        return false;
    };
    let expected = match kind {
        "scene" | "shot" => 1,
        "take" => 2,
        "panel" => 3,
        "layer" => 4,
        "clip" => 2,
        _ => return false,
    };
    rest.split('/').count() == expected && rest.split('/').all(is_valid_id)
}
