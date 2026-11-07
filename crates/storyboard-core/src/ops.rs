//! The small, validated edits accepted by a storyboard project.

use std::{
    collections::{BTreeSet, HashSet},
    error::Error,
    fmt,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    Author, Clip, ClipSource, Cut, ExtraFields, Layer, Panel, Pin, Position, Project, Scene, Shot,
    Sticky, Take, footprint::sorted, validate,
};

pub type Patch = Map<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Op {
    Batch {
        ops: Vec<Op>,
    },
    AddScene {
        id: Option<String>,
        title: String,
        index: Option<usize>,
    },
    RemoveScene {
        scene: String,
    },
    MoveScene {
        scene: String,
        index: usize,
    },
    UpdateScene {
        scene: String,
        patch: Patch,
    },
    AddShot {
        scene: String,
        id: Option<String>,
        title: String,
        index: Option<usize>,
    },
    RemoveShot {
        shot: String,
    },
    MoveShot {
        shot: String,
        index: usize,
    },
    UpdateShot {
        shot: String,
        patch: Patch,
    },
    AddTake {
        shot: String,
        id: Option<String>,
        name: String,
        index: Option<usize>,
    },
    RemoveTake {
        shot: String,
        take: String,
    },
    MoveTake {
        shot: String,
        take: String,
        index: usize,
    },
    UpdateTake {
        shot: String,
        take: String,
        patch: Patch,
    },
    SelectTake {
        shot: String,
        take: String,
    },
    DuplicateTake {
        shot: String,
        take: String,
        id: Option<String>,
        index: Option<usize>,
    },
    AddPanel {
        shot: String,
        take: String,
        id: Option<String>,
        time: f64,
        index: Option<usize>,
    },
    RemovePanel {
        shot: String,
        take: String,
        panel: String,
    },
    MovePanel {
        shot: String,
        take: String,
        panel: String,
        index: usize,
    },
    UpdatePanel {
        shot: String,
        take: String,
        panel: String,
        patch: Patch,
    },
    AddLayer {
        shot: String,
        take: String,
        panel: String,
        id: Option<String>,
        layer_type: String,
        index: Option<usize>,
    },
    RemoveLayer {
        shot: String,
        take: String,
        panel: String,
        layer: String,
    },
    MoveLayer {
        shot: String,
        take: String,
        panel: String,
        layer: String,
        index: usize,
    },
    UpdateLayer {
        shot: String,
        take: String,
        panel: String,
        layer: String,
        patch: Patch,
    },
    AddSticky {
        id: Option<String>,
        text: String,
        kind: String,
        author: Author,
        pin: Pin,
    },
    RemoveSticky {
        sticky: String,
    },
    MoveSticky {
        sticky: String,
        index: usize,
    },
    UpdateSticky {
        sticky: String,
        patch: Patch,
    },
    AddClip {
        cut: String,
        id: Option<String>,
        source: ClipSource,
        index: Option<usize>,
    },
    RemoveClip {
        cut: String,
        clip: String,
    },
    ReorderClip {
        cut: String,
        clip: String,
        index: usize,
    },
    UpdateClip {
        cut: String,
        clip: String,
        patch: Patch,
    },
    AddCut {
        id: Option<String>,
        name: String,
        index: Option<usize>,
    },
    RemoveCut {
        cut: String,
    },
    SetActiveCut {
        cut: Option<String>,
    },
    MoveShotBetweenScenes {
        shot: String,
        scene: String,
        index: usize,
    },
    AddRef {
        target: RefTarget,
        reference: String,
        index: Option<usize>,
    },
    RemoveRef {
        target: RefTarget,
        reference: String,
    },
    ResolveSticky {
        sticky: String,
    },
    ReplySticky {
        sticky: String,
        id: Option<String>,
        text: String,
        kind: String,
        author: Author,
    },
    MoveNode {
        node: String,
        position: Option<Position>,
    },
    /// Exact state restoration, emitted only as an inverse and excluded from public schemas.
    RestoreProject {
        project: Box<Project>,
    },
}

impl Op {
    pub fn is_internal(&self) -> bool {
        matches!(self, Self::RestoreProject { .. })
    }

    /// The authors a write proposes to store. Task 6 uses this before committing a write.
    pub fn sticky_authors(&self) -> Vec<&Author> {
        match self {
            Self::AddSticky { author, .. } | Self::ReplySticky { author, .. } => vec![author],
            Self::Batch { ops } => ops.iter().flat_map(Self::sticky_authors).collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "target")]
pub enum RefTarget {
    Shot { shot: String },
    Take { shot: String, take: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub inverse: Vec<Op>,
    pub footprints: Vec<String>,
    pub unpinned_stickies: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpError {
    pub message: String,
    pub valid: Vec<String>,
}

impl OpError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            valid: Vec::new(),
        }
    }
    fn options(message: impl Into<String>, valid: impl IntoIterator<Item = String>) -> Self {
        let mut valid: Vec<_> = valid.into_iter().collect();
        valid.sort();
        valid.dedup();
        Self {
            message: message.into(),
            valid,
        }
    }
}

impl fmt::Display for OpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}
impl Error for OpError {}

/// Applies one operation atomically. Any invalid result is discarded before the caller sees it.
pub fn apply(project: &mut Project, op: &Op) -> Result<Applied, OpError> {
    let before = project.clone();
    let mut next = project.clone();
    let mut effect = Effect::default();
    execute(&mut next, op, &mut effect)?;
    let issues = validate(&next);
    if !issues.is_empty() {
        return Err(OpError::options(
            format!(
                "operation would make the project invalid: {}",
                issues[0].message
            ),
            issues.iter().flat_map(|issue| issue.valid.clone()),
        ));
    }
    *project = next;
    Ok(Applied {
        inverse: vec![Op::RestoreProject {
            project: Box::new(before),
        }],
        footprints: sorted(effect.footprints),
        unpinned_stickies: sorted(effect.unpinned),
    })
}

#[derive(Default)]
struct Effect {
    footprints: Vec<String>,
    unpinned: Vec<String>,
}
impl Effect {
    fn touch(&mut self, value: impl Into<String>) {
        self.footprints.push(value.into());
    }
    fn unpinned(&mut self, values: Vec<String>) {
        for sticky in values {
            self.touch(format!("sticky/{sticky}"));
            self.unpinned.push(sticky);
        }
    }
}

fn execute(project: &mut Project, op: &Op, effect: &mut Effect) -> Result<(), OpError> {
    match op {
        Op::Batch { ops } => {
            for op in ops {
                execute(project, op, effect)?;
            }
        }
        Op::RestoreProject { project: saved } => {
            *project = (**saved).clone();
            effect.touch("project");
        }
        Op::AddScene { id, title, index } => {
            let id = next_id(project, "scene", id.as_deref())?;
            let destination = index.unwrap_or(project.scenes.len());
            insert(
                &mut project.scenes,
                destination,
                Scene {
                    id: id.clone(),
                    title: title.clone(),
                    shots: Vec::new(),
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("scene/{id}"));
            effect.touch("scene/order");
        }
        Op::RemoveScene { scene } => {
            let index = scene_index(project, scene)?;
            let contained: HashSet<_> = project.scenes[index]
                .shots
                .iter()
                .map(|shot| shot.id.clone())
                .collect();
            refuse_shots_in_cuts(project, &contained)?;
            let removed = project.scenes.remove(index);
            effect.touch(format!("scene/{}", removed.id));
            effect.touch("scene/order");
            for shot in &removed.shots {
                if project.layout.positions.remove(&shot.id).is_some() {
                    effect.touch(format!("layout/{}", shot.id));
                }
            }
            effect.unpinned(unpin(project, |pin| pin_scene_or_shot(pin, &removed)));
        }
        Op::MoveScene { scene, index } => {
            move_item(&mut project.scenes, scene, *index, |scene| &scene.id)?;
            effect.touch("scene/order");
        }
        Op::UpdateScene { scene, patch } => {
            patch_value(scene_mut(project, scene)?, patch, &["title"])?;
            for key in patch.keys() {
                effect.touch(format!("scene/{scene}/field/{key}"));
            }
        }
        Op::AddShot {
            scene,
            id,
            title,
            index,
        } => {
            let shot_id = next_id(project, "shot", id.as_deref())?;
            let take_id = next_id(project, "take", None)?;
            let panel_id = next_id(project, "panel", None)?;
            let shot = Shot {
                id: shot_id.clone(),
                title: title.clone(),
                action: String::new(),
                dialogue: String::new(),
                speaker: String::new(),
                camera: String::new(),
                notes: String::new(),
                duration: 1.0,
                status: "draft".into(),
                selected_take: take_id.clone(),
                takes: vec![Take {
                    id: take_id,
                    name: "Take 1".into(),
                    panels: vec![blank_panel(panel_id)],
                    refs: Vec::new(),
                    extra: ExtraFields::new(),
                }],
                refs: Vec::new(),
                extra: ExtraFields::new(),
            };
            let scene = scene_mut(project, scene)?;
            let destination = index.unwrap_or(scene.shots.len());
            insert(&mut scene.shots, destination, shot)?;
            effect.touch(format!("shot/{shot_id}"));
            effect.touch(format!("scene/{}/order", scene.id));
        }
        Op::RemoveShot { shot } => {
            refuse_shots_in_cuts(project, &HashSet::from([shot.clone()]))?;
            let (scene, index) = shot_location(project, shot)?;
            let removed = project.scenes[scene].shots.remove(index);
            effect.touch(format!("shot/{}", removed.id));
            effect.touch(format!("scene/{}/order", project.scenes[scene].id));
            effect.touch(format!("layout/{}", removed.id));
            project.layout.positions.remove(&removed.id);
            effect.unpinned(unpin(project, |pin| pin_shot(pin, &removed)));
        }
        Op::MoveShot { shot, index } => {
            let (scene, _) = shot_location(project, shot)?;
            let scene_id = project.scenes[scene].id.clone();
            move_item(&mut project.scenes[scene].shots, shot, *index, |shot| {
                &shot.id
            })?;
            effect.touch(format!("scene/{scene_id}/order"));
        }
        Op::UpdateShot { shot, patch } => {
            patch_value(
                shot_mut(project, shot)?,
                patch,
                &[
                    "title", "action", "dialogue", "speaker", "camera", "notes", "duration",
                    "status",
                ],
            )?;
            for key in patch.keys() {
                effect.touch(format!("shot/{shot}/field/{key}"));
            }
        }
        Op::AddTake {
            shot,
            id,
            name,
            index,
        } => {
            let id = next_id(project, "take", id.as_deref())?;
            let shot = shot_mut(project, shot)?;
            let destination = index.unwrap_or(shot.takes.len());
            insert(
                &mut shot.takes,
                destination,
                Take {
                    id: id.clone(),
                    name: name.clone(),
                    panels: Vec::new(),
                    refs: Vec::new(),
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("take/{}/{id}", shot.id));
            effect.touch(format!("shot/{}/takes/order", shot.id));
        }
        Op::RemoveTake { shot, take } => {
            if project.cuts.iter().any(|cut| cut.clips.iter().any(|clip| matches!(&clip.source, ClipSource::Shot(source) if source.shot == *shot && source.take.as_deref() == Some(take)))) { return Err(OpError::new("cannot remove a take explicitly used by a clip")); }
            let (removed, reselected) = {
                let candidate = shot_mut(project, shot)?;
                if candidate.takes.len() == 1 {
                    return Err(OpError::new("cannot remove a shot's last take"));
                }
                let index = by_id(&candidate.takes, take, |take| &take.id)?;
                let removed = candidate.takes.remove(index);
                let reselected = candidate.selected_take == removed.id;
                if reselected {
                    candidate.selected_take = candidate.takes[0].id.clone();
                }
                (removed, reselected)
            };
            if reselected {
                effect.touch(format!("shot/{shot}/field/selected_take"));
            }
            effect.touch(format!("take/{shot}/{}", removed.id));
            effect.touch(format!("shot/{shot}/takes/order"));
            effect.unpinned(unpin(project, |pin| pin_take(pin, shot, &removed)));
        }
        Op::MoveTake { shot, take, index } => {
            let shot = shot_mut(project, shot)?;
            move_item(&mut shot.takes, take, *index, |take| &take.id)?;
            effect.touch(format!("shot/{}/takes/order", shot.id));
        }
        Op::UpdateTake { shot, take, patch } => {
            patch_value(take_mut(project, shot, take)?, patch, &["name"])?;
            for key in patch.keys() {
                effect.touch(format!("take/{shot}/{take}/field/{key}"));
            }
        }
        Op::SelectTake { shot, take } => {
            let shot_obj = shot_mut(project, shot)?;
            if !shot_obj.takes.iter().any(|item| item.id == *take) {
                return Err(options_for(
                    "unknown take",
                    shot_obj.takes.iter().map(|take| take.id.clone()),
                ));
            }
            shot_obj.selected_take = take.clone();
            effect.touch(format!("shot/{shot}/field/selected_take"));
        }
        Op::DuplicateTake {
            shot,
            take,
            id,
            index,
        } => {
            let id = next_id(project, "take", id.as_deref())?;
            let mut duplicate = {
                let shot_obj = shot_mut(project, shot)?;
                shot_obj.takes[by_id(&shot_obj.takes, take, |take| &take.id)?].clone()
            };
            duplicate.id = id.clone();
            freshen_take(project, &mut duplicate);
            let shot_obj = shot_mut(project, shot)?;
            let destination = index.unwrap_or(shot_obj.takes.len());
            insert(&mut shot_obj.takes, destination, duplicate)?;
            effect.touch(format!("take/{shot}/{id}"));
            effect.touch(format!("shot/{shot}/takes/order"));
        }
        Op::AddPanel {
            shot,
            take,
            id,
            time,
            index,
        } => {
            let id = next_id(project, "panel", id.as_deref())?;
            let take = take_mut(project, shot, take)?;
            let destination = index.unwrap_or(take.panels.len());
            insert(
                &mut take.panels,
                destination,
                Panel {
                    id: id.clone(),
                    time: *time,
                    title: String::new(),
                    direction: String::new(),
                    background: String::new(),
                    layers: Vec::new(),
                    strokes: Vec::new(),
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("panel/{shot}/{}/{}", take.id, id));
            effect.touch(format!("take/{shot}/{}/panels/order", take.id));
        }
        Op::RemovePanel { shot, take, panel } => {
            let removed = {
                let take_obj = take_mut(project, shot, take)?;
                take_obj
                    .panels
                    .remove(by_id(&take_obj.panels, panel, |panel| &panel.id)?)
            };
            effect.touch(format!("panel/{shot}/{take}/{}", removed.id));
            effect.touch(format!("take/{shot}/{take}/panels/order"));
            effect.unpinned(unpin(project, |pin| pin_panel(pin, shot, take, &removed)));
        }
        Op::MovePanel {
            shot,
            take,
            panel,
            index,
        } => {
            let take_obj = take_mut(project, shot, take)?;
            move_item(&mut take_obj.panels, panel, *index, |panel| &panel.id)?;
            effect.touch(format!("take/{shot}/{take}/panels/order"));
        }
        Op::UpdatePanel {
            shot,
            take,
            panel,
            patch,
        } => {
            patch_value(
                panel_mut(project, shot, take, panel)?,
                patch,
                &["time", "title", "direction", "background"],
            )?;
            for key in patch.keys() {
                effect.touch(format!("panel/{shot}/{take}/{panel}/field/{key}"));
            }
        }
        Op::AddLayer {
            shot,
            take,
            panel,
            id,
            layer_type,
            index,
        } => {
            let id = next_id(project, "layer", id.as_deref())?;
            let (width, height) = (project.format.width as f64, project.format.height as f64);
            let panel = panel_mut(project, shot, take, panel)?;
            let destination = index.unwrap_or(panel.layers.len());
            insert(
                &mut panel.layers,
                destination,
                Layer {
                    id: id.clone(),
                    layer_type: layer_type.clone(),
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                    opacity: 1.0,
                    hidden: false,
                    label: String::new(),
                    src: None,
                    fit: None,
                    crop: None,
                    text: None,
                    font_size: None,
                    weight: None,
                    align: None,
                    color: None,
                    fill: None,
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("layer/{shot}/{take}/{}/{}", panel.id, id));
            effect.touch(format!("panel/{shot}/{take}/{}/layers/order", panel.id));
        }
        Op::RemoveLayer {
            shot,
            take,
            panel,
            layer,
        } => {
            let removed = {
                let panel_obj = panel_mut(project, shot, take, panel)?;
                panel_obj
                    .layers
                    .remove(by_id(&panel_obj.layers, layer, |layer| &layer.id)?)
            };
            effect.touch(format!("layer/{shot}/{take}/{panel}/{}", removed.id));
            effect.touch(format!("panel/{shot}/{take}/{panel}/layers/order"));
            effect.unpinned(unpin(project, |pin| {
                pin_layer(pin, shot, take, panel, &removed)
            }));
        }
        Op::MoveLayer {
            shot,
            take,
            panel,
            layer,
            index,
        } => {
            let panel_obj = panel_mut(project, shot, take, panel)?;
            move_item(&mut panel_obj.layers, layer, *index, |layer| &layer.id)?;
            effect.touch(format!("panel/{shot}/{take}/{panel}/layers/order"));
        }
        Op::UpdateLayer {
            shot,
            take,
            panel,
            layer,
            patch,
        } => {
            patch_value(
                layer_mut(project, shot, take, panel, layer)?,
                patch,
                &[
                    "type",
                    "x",
                    "y",
                    "width",
                    "height",
                    "opacity",
                    "hidden",
                    "label",
                    "src",
                    "fit",
                    "crop",
                    "text",
                    "font_size",
                    "weight",
                    "align",
                    "color",
                    "fill",
                ],
            )?;
            for key in patch.keys() {
                effect.touch(format!("layer/{shot}/{take}/{panel}/{layer}/field/{key}"));
            }
        }
        Op::AddSticky {
            id,
            text,
            kind,
            author,
            pin,
        } => {
            let id = next_id(project, "sticky", id.as_deref())?;
            project.stickies.push(Sticky {
                id: id.clone(),
                text: text.clone(),
                kind: kind.clone(),
                author: author.clone(),
                pin: pin.clone(),
                reply_to: None,
                resolved: false,
                created: now(),
                extra: ExtraFields::new(),
            });
            effect.touch(format!("sticky/{id}"));
            effect.touch("sticky/order");
        }
        Op::RemoveSticky { sticky } => {
            if project
                .stickies
                .iter()
                .any(|item| item.reply_to.as_deref() == Some(sticky))
            {
                return Err(OpError::new("cannot remove a sticky with replies"));
            }
            let index = by_id(&project.stickies, sticky, |sticky| &sticky.id)?;
            project.stickies.remove(index);
            project.layout.positions.remove(sticky);
            effect.touch(format!("sticky/{sticky}"));
            effect.touch("sticky/order");
            effect.touch(format!("layout/{sticky}"));
        }
        Op::MoveSticky { sticky, index } => {
            move_item(&mut project.stickies, sticky, *index, |sticky| &sticky.id)?;
            effect.touch("sticky/order");
        }
        Op::UpdateSticky { sticky, patch } => {
            patch_value(
                sticky_mut(project, sticky)?,
                patch,
                &["text", "kind", "pin"],
            )?;
            for key in patch.keys() {
                effect.touch(format!("sticky/{sticky}/field/{key}"));
            }
        }
        Op::AddClip {
            cut,
            id,
            source,
            index,
        } => {
            let id = next_id(project, "clip", id.as_deref())?;
            let cut = cut_mut(project, cut)?;
            let destination = index.unwrap_or(cut.clips.len());
            insert(
                &mut cut.clips,
                destination,
                Clip {
                    id: id.clone(),
                    source: source.clone(),
                    in_frame: 0,
                    out_frame: None,
                    slot: None,
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("clip/{}/{id}", cut.id));
            effect.touch(format!("cut/{}/order", cut.id));
        }
        Op::RemoveClip { cut, clip } => {
            {
                let cut_obj = cut_mut(project, cut)?;
                let index = by_id(&cut_obj.clips, clip, |clip| &clip.id)?;
                cut_obj.clips.remove(index);
            }
            effect.touch(format!("clip/{cut}/{clip}"));
            effect.touch(format!("cut/{cut}/order"));
            effect.unpinned(unpin(project, |pin| matches!(pin, Pin::Clip { cut: pin_cut, clip: pin_clip } if pin_cut == cut && pin_clip == clip)));
        }
        Op::ReorderClip { cut, clip, index } => {
            let cut = cut_mut(project, cut)?;
            move_item(&mut cut.clips, clip, *index, |clip| &clip.id)?;
            effect.touch(format!("cut/{}/order", cut.id));
        }
        Op::UpdateClip { cut, clip, patch } => {
            let clip = clip_mut(project, cut, clip)?;
            patch_value(clip, patch, &["source", "in", "out", "slot"])?;
            for key in patch.keys() {
                effect.touch(format!("clip/{cut}/{}/field/{key}", clip.id));
            }
        }
        Op::AddCut { id, name, index } => {
            let id = next_id(project, "cut", id.as_deref())?;
            let destination = index.unwrap_or(project.cuts.len());
            insert(
                &mut project.cuts,
                destination,
                Cut {
                    id: id.clone(),
                    name: name.clone(),
                    clips: Vec::new(),
                    extra: ExtraFields::new(),
                },
            )?;
            effect.touch(format!("cut/{id}"));
            effect.touch("cut/order");
        }
        Op::RemoveCut { cut } => {
            if project.cuts.iter().any(|candidate| candidate.id != *cut && candidate.clips.iter().any(|clip| matches!(&clip.source, ClipSource::Cut(source) if source.cut == *cut))) { return Err(OpError::new("cannot remove a cut used by another cut")); }
            let index = by_id(&project.cuts, cut, |cut| &cut.id)?;
            project.cuts.remove(index);
            if project.active_cut.as_deref() == Some(cut) {
                project.active_cut = None;
                effect.touch("active_cut");
            }
            project.layout.positions.remove(cut);
            effect.touch(format!("cut/{cut}"));
            effect.touch("cut/order");
            effect.touch(format!("layout/{cut}"));
            effect.unpinned(unpin(
                project,
                |pin| matches!(pin, Pin::Clip { cut: pin_cut, .. } if pin_cut == cut),
            ));
        }
        Op::SetActiveCut { cut } => {
            if let Some(cut) = cut
                && !project.cuts.iter().any(|candidate| candidate.id == *cut)
            {
                return Err(options_for(
                    "unknown cut",
                    project.cuts.iter().map(|cut| cut.id.clone()),
                ));
            }
            project.active_cut = cut.clone();
            effect.touch("active_cut");
        }
        Op::MoveShotBetweenScenes { shot, scene, index } => {
            let (from, at) = shot_location(project, shot)?;
            let moving = project.scenes[from].shots.remove(at);
            let from_id = project.scenes[from].id.clone();
            let destination = scene_mut(project, scene)?;
            insert(&mut destination.shots, *index, moving)?;
            effect.touch(format!("scene/{from_id}/order"));
            effect.touch(format!("scene/{}/order", destination.id));
        }
        Op::AddRef {
            target,
            reference,
            index,
        } => {
            let refs = refs_mut(project, target)?;
            insert(refs, index.unwrap_or(refs.len()), reference.clone())?;
            effect.touch(ref_footprint(target));
        }
        Op::RemoveRef { target, reference } => {
            let refs = refs_mut(project, target)?;
            let index = refs
                .iter()
                .position(|value| value == reference)
                .ok_or_else(|| OpError::new("unknown ref"))?;
            refs.remove(index);
            effect.touch(ref_footprint(target));
        }
        Op::ResolveSticky { sticky } => {
            let ids = thread_ids(project, sticky)?;
            if ids
                .iter()
                .all(|id| sticky_mut(project, id).is_ok_and(|item| item.resolved))
            {
                return Err(OpError::new("sticky thread is already resolved"));
            }
            for id in ids {
                sticky_mut(project, &id)?.resolved = true;
                effect.touch(format!("sticky/{id}/field/resolved"));
            }
        }
        Op::ReplySticky {
            sticky,
            id,
            text,
            kind,
            author,
        } => {
            let _ = sticky_mut(project, sticky)?;
            let id = next_id(project, "sticky", id.as_deref())?;
            project.stickies.push(Sticky {
                id: id.clone(),
                text: text.clone(),
                kind: kind.clone(),
                author: author.clone(),
                pin: Pin::None,
                reply_to: Some(sticky.clone()),
                resolved: false,
                created: now(),
                extra: ExtraFields::new(),
            });
            effect.touch(format!("sticky/{id}"));
            effect.touch("sticky/order");
        }
        Op::MoveNode { node, position } => {
            if let Some(position) = position {
                project
                    .layout
                    .positions
                    .insert(node.clone(), position.clone());
            } else {
                project.layout.positions.remove(node);
            }
            effect.touch(format!("layout/{node}"));
        }
    }
    Ok(())
}

fn blank_panel(id: String) -> Panel {
    Panel {
        id,
        time: 0.0,
        title: String::new(),
        direction: String::new(),
        background: String::new(),
        layers: Vec::new(),
        strokes: Vec::new(),
        extra: ExtraFields::new(),
    }
}
fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("RFC 3339 formatting is supported")
}
fn insert<T>(items: &mut Vec<T>, index: usize, item: T) -> Result<(), OpError> {
    if index > items.len() {
        Err(OpError::options(
            "index is outside the list",
            (0..=items.len()).map(|index| index.to_string()),
        ))
    } else {
        items.insert(index, item);
        Ok(())
    }
}
fn by_id<T>(items: &[T], wanted: &str, id: impl Fn(&T) -> &String) -> Result<usize, OpError> {
    items
        .iter()
        .position(|item| id(item) == wanted)
        .ok_or_else(|| options_for("unknown id", items.iter().map(id).cloned()))
}
fn move_item<T>(
    items: &mut Vec<T>,
    wanted: &str,
    index: usize,
    id: impl Fn(&T) -> &String,
) -> Result<(), OpError> {
    let old = by_id(items, wanted, id)?;
    let item = items.remove(old);
    let destination = index.min(items.len());
    items.insert(destination, item);
    Ok(())
}
fn options_for(message: &str, values: impl IntoIterator<Item = String>) -> OpError {
    OpError::options(message, values)
}

fn scene_index(project: &Project, scene: &str) -> Result<usize, OpError> {
    by_id(&project.scenes, scene, |scene| &scene.id)
}
fn scene_mut<'a>(project: &'a mut Project, scene: &str) -> Result<&'a mut Scene, OpError> {
    let index = scene_index(project, scene)?;
    Ok(&mut project.scenes[index])
}
fn shot_location(project: &Project, shot: &str) -> Result<(usize, usize), OpError> {
    project
        .scenes
        .iter()
        .enumerate()
        .find_map(|(scene, value)| {
            value
                .shots
                .iter()
                .position(|item| item.id == shot)
                .map(|index| (scene, index))
        })
        .ok_or_else(|| {
            options_for(
                "unknown shot",
                project
                    .scenes
                    .iter()
                    .flat_map(|scene| scene.shots.iter())
                    .map(|shot| shot.id.clone()),
            )
        })
}
fn shot_mut<'a>(project: &'a mut Project, shot: &str) -> Result<&'a mut Shot, OpError> {
    let (scene, shot) = shot_location(project, shot)?;
    Ok(&mut project.scenes[scene].shots[shot])
}
fn take_mut<'a>(project: &'a mut Project, shot: &str, take: &str) -> Result<&'a mut Take, OpError> {
    let shot = shot_mut(project, shot)?;
    let index = by_id(&shot.takes, take, |take| &take.id)?;
    Ok(&mut shot.takes[index])
}
fn panel_mut<'a>(
    project: &'a mut Project,
    shot: &str,
    take: &str,
    panel: &str,
) -> Result<&'a mut Panel, OpError> {
    let take = take_mut(project, shot, take)?;
    let index = by_id(&take.panels, panel, |panel| &panel.id)?;
    Ok(&mut take.panels[index])
}
fn layer_mut<'a>(
    project: &'a mut Project,
    shot: &str,
    take: &str,
    panel: &str,
    layer: &str,
) -> Result<&'a mut Layer, OpError> {
    let panel = panel_mut(project, shot, take, panel)?;
    let index = by_id(&panel.layers, layer, |layer| &layer.id)?;
    Ok(&mut panel.layers[index])
}
fn sticky_mut<'a>(project: &'a mut Project, sticky: &str) -> Result<&'a mut Sticky, OpError> {
    let index = by_id(&project.stickies, sticky, |sticky| &sticky.id)?;
    Ok(&mut project.stickies[index])
}
fn cut_mut<'a>(project: &'a mut Project, cut: &str) -> Result<&'a mut Cut, OpError> {
    let index = by_id(&project.cuts, cut, |cut| &cut.id)?;
    Ok(&mut project.cuts[index])
}
fn clip_mut<'a>(project: &'a mut Project, cut: &str, clip: &str) -> Result<&'a mut Clip, OpError> {
    let cut = cut_mut(project, cut)?;
    let index = by_id(&cut.clips, clip, |clip| &clip.id)?;
    Ok(&mut cut.clips[index])
}

fn patch_value<T>(target: &mut T, patch: &Patch, valid: &[&str]) -> Result<(), OpError>
where
    T: Serialize + for<'de> Deserialize<'de>,
{
    for key in patch.keys() {
        if !valid.contains(&key.as_str()) {
            return Err(OpError::options(
                format!("unknown patch field {key}"),
                valid.iter().map(|field| (*field).to_owned()),
            ));
        }
    }
    let mut value =
        serde_json::to_value(&*target).map_err(|error| OpError::new(error.to_string()))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| OpError::new("patch target is not an object"))?;
    for (key, value) in patch {
        object.insert(key.clone(), value.clone());
    }
    *target = serde_json::from_value(value)
        .map_err(|error| OpError::new(format!("invalid patch: {error}")))?;
    Ok(())
}

fn next_id(project: &Project, kind: &str, requested: Option<&str>) -> Result<String, OpError> {
    let used = kind_ids(project, kind);
    if let Some(requested) = requested {
        if used.contains(requested) {
            return Err(OpError::new(format!(
                "{kind} id {requested} is already live"
            )));
        }
        return Ok(requested.to_owned());
    }
    for number in 1.. {
        let id = format!("{kind}-{number}");
        if !used.contains(&id) {
            return Ok(id);
        }
    }
    unreachable!("an unbounded id space has a vacancy")
}

fn freshen_take(project: &Project, take: &mut Take) {
    let mut panels = kind_ids(project, "panel");
    let mut layers = kind_ids(project, "layer");
    for panel in &mut take.panels {
        panel.id = fresh_from(&mut panels, "panel");
        for layer in &mut panel.layers {
            layer.id = fresh_from(&mut layers, "layer");
        }
    }
}

fn fresh_from(used: &mut HashSet<String>, kind: &str) -> String {
    for number in 1.. {
        let id = format!("{kind}-{number}");
        if used.insert(id.clone()) {
            return id;
        }
    }
    unreachable!("an unbounded id space has a vacancy")
}
fn kind_ids(project: &Project, kind: &str) -> HashSet<String> {
    match kind {
        "scene" => project.scenes.iter().map(|item| item.id.clone()).collect(),
        "shot" => project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .map(|item| item.id.clone())
            .collect(),
        "take" => project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .flat_map(|shot| &shot.takes)
            .map(|item| item.id.clone())
            .collect(),
        "panel" => project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .flat_map(|shot| &shot.takes)
            .flat_map(|take| &take.panels)
            .map(|item| item.id.clone())
            .collect(),
        "layer" => project
            .scenes
            .iter()
            .flat_map(|scene| &scene.shots)
            .flat_map(|shot| &shot.takes)
            .flat_map(|take| &take.panels)
            .flat_map(|panel| &panel.layers)
            .map(|item| item.id.clone())
            .collect(),
        "cut" => project.cuts.iter().map(|item| item.id.clone()).collect(),
        "clip" => project
            .cuts
            .iter()
            .flat_map(|cut| &cut.clips)
            .map(|item| item.id.clone())
            .collect(),
        "sticky" => project
            .stickies
            .iter()
            .map(|item| item.id.clone())
            .collect(),
        _ => HashSet::new(),
    }
}

fn refuse_shots_in_cuts(project: &Project, shots: &HashSet<String>) -> Result<(), OpError> {
    let names: BTreeSet<_> = project.cuts.iter().filter(|cut| cut.clips.iter().any(|clip| matches!(&clip.source, ClipSource::Shot(source) if shots.contains(&source.shot)))).map(|cut| if cut.name.is_empty() { cut.id.clone() } else { cut.name.clone() }).collect();
    if names.is_empty() {
        Ok(())
    } else {
        Err(OpError::options(
            format!(
                "cannot remove shots used in cuts: {}",
                names.iter().cloned().collect::<Vec<_>>().join(", ")
            ),
            names,
        ))
    }
}
fn unpin(project: &mut Project, predicate: impl Fn(&Pin) -> bool) -> Vec<String> {
    project
        .stickies
        .iter_mut()
        .filter_map(|sticky| {
            if predicate(&sticky.pin) {
                sticky.pin = Pin::None;
                Some(sticky.id.clone())
            } else {
                None
            }
        })
        .collect()
}
fn pin_scene_or_shot(pin: &Pin, scene: &Scene) -> bool {
    match pin {
        Pin::Scene(id) => id == &scene.id,
        Pin::Shot(id) => scene.shots.iter().any(|shot| &shot.id == id),
        Pin::Take { shot, .. } | Pin::Panel { shot, .. } | Pin::Layer { shot, .. } => {
            scene.shots.iter().any(|item| &item.id == shot)
        }
        _ => false,
    }
}
fn pin_shot(pin: &Pin, shot: &Shot) -> bool {
    matches!(pin, Pin::Shot(id) if id == &shot.id)
        || matches!(pin, Pin::Take { shot: id, .. } | Pin::Panel { shot: id, .. } | Pin::Layer { shot: id, .. } if id == &shot.id)
}
fn pin_take(pin: &Pin, shot: &str, take: &Take) -> bool {
    matches!(pin, Pin::Take { shot: pin_shot, take: pin_take } if pin_shot == shot && pin_take == &take.id)
        || matches!(pin, Pin::Panel { shot: pin_shot, take: pin_take, .. } | Pin::Layer { shot: pin_shot, take: pin_take, .. } if pin_shot == shot && pin_take == &take.id)
}
fn pin_panel(pin: &Pin, shot: &str, take: &str, panel: &Panel) -> bool {
    matches!(pin, Pin::Panel { shot: pin_shot, take: pin_take, panel: pin_panel } if pin_shot == shot && pin_take == take && pin_panel == &panel.id)
        || matches!(pin, Pin::Layer { shot: pin_shot, take: pin_take, panel: pin_panel, .. } if pin_shot == shot && pin_take == take && pin_panel == &panel.id)
}
fn pin_layer(pin: &Pin, shot: &str, take: &str, panel: &str, layer: &Layer) -> bool {
    matches!(pin, Pin::Layer { shot: pin_shot, take: pin_take, panel: pin_panel, layer: pin_layer } if pin_shot == shot && pin_take == take && pin_panel == panel && pin_layer == &layer.id)
}

fn refs_mut<'a>(
    project: &'a mut Project,
    target: &RefTarget,
) -> Result<&'a mut Vec<String>, OpError> {
    match target {
        RefTarget::Shot { shot } => Ok(&mut shot_mut(project, shot)?.refs),
        RefTarget::Take { shot, take } => Ok(&mut take_mut(project, shot, take)?.refs),
    }
}
fn ref_footprint(target: &RefTarget) -> String {
    match target {
        RefTarget::Shot { shot } => format!("shot/{shot}/refs"),
        RefTarget::Take { shot, take } => format!("take/{shot}/{take}/refs"),
    }
}
fn thread_ids(project: &Project, sticky: &str) -> Result<Vec<String>, OpError> {
    let root = root_id(project, sticky)?;
    Ok(project
        .stickies
        .iter()
        .filter(|candidate| root_id(project, &candidate.id).ok().as_deref() == Some(root.as_str()))
        .map(|sticky| sticky.id.clone())
        .collect())
}
fn root_id(project: &Project, sticky: &str) -> Result<String, OpError> {
    let mut id = sticky.to_owned();
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(id.clone()) {
            return Err(OpError::new("sticky reply cycle"));
        }
        let current = project
            .stickies
            .iter()
            .find(|candidate| candidate.id == id)
            .ok_or_else(|| OpError::new("unknown sticky"))?;
        match &current.reply_to {
            Some(parent) => id = parent.clone(),
            None => return Ok(id),
        }
    }
}
