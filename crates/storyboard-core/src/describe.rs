use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{
    Author, CompileError, Layer, LayerKind, Occurrence, Pin, Project, ReviewStatus, Source, Sticky,
    StickyKind, Take, Timing, compile::compile_cut_with_memo, compile_cut,
};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct StickyFilter {
    pub kind: Option<StickyKind>,
    pub author: Option<Author>,
    pub pinned: Option<Pin>,
    pub resolved: Option<bool>,
}

/// Returns `{title, fps, format, root_cut, cuts:[{id,name,items,frames,error?}], scenes:[{id,title,takes:[{id,name,duration,keyframes}]}], unresolved_stickies, project_stickies:[sticky]}`.
pub fn project(project: &Project) -> Value {
    let mut memo = HashMap::new();
    let cuts = project
        .cuts
        .iter()
        .map(
            |cut| match compile_cut_with_memo(project, &cut.id, &mut memo) {
                Ok(compiled) => json!({
                    "id": cut.id,
                    "name": cut.name,
                    "items": cut.items.len(),
                    "frames": compiled.total_frames,
                }),
                Err(error) => json!({
                    "id": cut.id,
                    "name": cut.name,
                    "items": cut.items.len(),
                    "frames": Value::Null,
                    "error": format!("{error:?}"),
                }),
            },
        )
        .collect::<Vec<_>>();
    let scenes = project
        .scenes
        .iter()
        .map(|scene| {
            let takes = scene
                .takes
                .iter()
                .map(|take| {
                    json!({
                        "id": take.id,
                        "name": take.name,
                        "duration": take.body.duration,
                        "keyframes": take.body.keyframes.len(),
                    })
                })
                .collect::<Vec<_>>();
            json!({ "id": scene.id, "title": scene.title, "takes": takes })
        })
        .collect::<Vec<_>>();

    json!({
        "title": project.title,
        "fps": project.fps,
        "format": { "width": project.format.width, "height": project.format.height },
        "root_cut": project.root_cut,
        "cuts": cuts,
        "scenes": scenes,
        "unresolved_stickies": project.stickies.iter().filter(|sticky| !sticky.resolved).count(),
        "project_stickies": stickies_where(project, |sticky| matches!(sticky.pinned_to, Pin::None)),
    })
}

/// Returns `{id, name, total_frames, warnings, items:[{index,id,scene_id,scene_title,take_id,take_name,nested_cut,in_frame,out_frame,timing,slot_frames,frames,stickies:[sticky]}]}`.
pub fn cut(project: &Project, cut_id: &str) -> Result<Value, CompileError> {
    let cut = project
        .cuts
        .iter()
        .find(|cut| cut.id == cut_id)
        .ok_or_else(|| CompileError::MissingCut(cut_id.into()))?;
    let compiled = compile_cut(project, cut_id)?;
    let items = cut
        .items
        .iter()
        .enumerate()
        .map(|(index, occurrence)| {
            let item = compiled
                .items
                .get(index)
                .expect("compiler produces one span per cut occurrence");
            debug_assert_eq!(item.occurrence_id, occurrence.id);
            occurrence_value(project, cut_id, occurrence, index, item.frames)
        })
        .collect::<Vec<_>>();

    Ok(json!({
        "id": cut.id,
        "name": cut.name,
        "total_frames": compiled.total_frames,
        "warnings": compiled.warnings,
        "items": items,
    }))
}

/// Returns `{id, title, used_in:[cut ids], stickies:[sticky], takes:[{id,name,duration,text:{..},keyframes:[{id,time,title}]}]}`.
pub fn scene(project: &Project, scene_id: &str) -> Option<Value> {
    let scene = project.scenes.iter().find(|scene| scene.id == scene_id)?;
    let used_in = project
        .cuts
        .iter()
        .filter(|cut| {
            cut.items.iter().any(|occurrence| {
                matches!(&occurrence.source, Source::Scene { scene_id: source_scene_id, .. } if source_scene_id == scene_id)
            })
        })
        .map(|cut| cut.id.clone())
        .collect::<Vec<_>>();
    let takes = scene
        .takes
        .iter()
        .map(|take| {
            json!({
                "id": take.id,
                "name": take.name,
                "duration": take.body.duration,
                "text": text_value(take),
                "keyframes": take.body.keyframes.iter().map(|keyframe| json!({
                    "id": keyframe.id,
                    "time": keyframe.time,
                    "title": keyframe.title,
                })).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();

    Some(json!({
        "id": scene.id,
        "title": scene.title,
        "used_in": used_in,
        "stickies": stickies_where(project, |sticky| {
            matches!(&sticky.pinned_to, Pin::Scene { id } if id == scene_id)
        }),
        "takes": takes,
    }))
}

/// Returns `{scene:{id,title}, take:{id,name,duration,text}, keyframe:{id,time,title,direction,background,review_status}, layers:[{id,type,x,y,width,height,opacity,hidden,label,extra,text?,font_size?,weight?,align?,color?,src?,fit?,crop?,fill?}], stickies:{keyframe:[sticky],scene:[sticky],project:[sticky],occurrences:[{cut,occurrence,stickies:[sticky]}]}}`.
pub fn frame(project: &Project, scene_id: &str, take_id: &str, keyframe_id: &str) -> Option<Value> {
    let scene = project.scenes.iter().find(|scene| scene.id == scene_id)?;
    let take = scene.takes.iter().find(|take| take.id == take_id)?;
    let keyframe = take
        .body
        .keyframes
        .iter()
        .find(|keyframe| keyframe.id == keyframe_id)?;
    let occurrences = project
        .cuts
        .iter()
        .flat_map(|cut| {
            cut.items.iter().filter_map(move |occurrence| match &occurrence.source {
                Source::Scene {
                    scene_id: occurrence_scene_id,
                    take_id: occurrence_take_id,
                } if occurrence_scene_id == scene_id && occurrence_take_id == take_id => Some(json!({
                    "cut": cut.id,
                    "occurrence": occurrence.id,
                    "stickies": stickies_where(project, |sticky| {
                        matches!(&sticky.pinned_to, Pin::Occurrence { cut: pinned_cut, id } if pinned_cut == &cut.id && id == &occurrence.id)
                    }),
                })),
                _ => None,
            })
        })
        .collect::<Vec<_>>();

    Some(json!({
        "scene": { "id": scene.id, "title": scene.title },
        "take": {
            "id": take.id,
            "name": take.name,
            "duration": take.body.duration,
            "text": text_value(take),
        },
        "keyframe": {
            "id": keyframe.id,
            "time": keyframe.time,
            "title": keyframe.title,
            "direction": keyframe.direction,
            "background": keyframe.background,
            "review_status": review_status_value(&keyframe.review_status),
        },
        "layers": keyframe.layers.iter().map(layer_value).collect::<Vec<_>>(),
        "stickies": {
            "keyframe": stickies_where(project, |sticky| {
                matches!(&sticky.pinned_to, Pin::Keyframe { scene, take, id } if scene == scene_id && take == take_id && id == keyframe_id)
            }),
            "scene": stickies_where(project, |sticky| {
                matches!(&sticky.pinned_to, Pin::Scene { id } if id == scene_id)
            }),
            "project": stickies_where(project, |sticky| {
                matches!(sticky.pinned_to, Pin::None) && matches!(sticky.kind, StickyKind::Direction)
            }),
            "occurrences": occurrences,
        },
    }))
}

/// Returns an array of `{id, kind, author, text, pinned_to, resolved, created}` stickies matching every populated filter field; without `resolved`, only unresolved stickies are returned.
pub fn stickies(project: &Project, filter: &StickyFilter) -> Value {
    Value::Array(
        project
            .stickies
            .iter()
            .filter(|sticky| match filter.resolved {
                Some(resolved) => sticky.resolved == resolved,
                None => !sticky.resolved,
            })
            .filter(|sticky| filter.kind.as_ref().is_none_or(|kind| sticky.kind == *kind))
            .filter(|sticky| {
                filter
                    .author
                    .as_ref()
                    .is_none_or(|author| sticky.author == *author)
            })
            .filter(|sticky| {
                filter
                    .pinned
                    .as_ref()
                    .is_none_or(|pinned| sticky.pinned_to == *pinned)
            })
            .map(sticky_value)
            .collect(),
    )
}

fn occurrence_value(
    project: &Project,
    cut_id: &str,
    occurrence: &Occurrence,
    index: usize,
    frames: u64,
) -> Value {
    let (scene_id, scene_title, take_id, take_name, nested_cut) = match &occurrence.source {
        Source::Scene { scene_id, take_id } => {
            let scene = project.scenes.iter().find(|scene| scene.id == *scene_id);
            let take = scene.and_then(|scene| scene.takes.iter().find(|take| take.id == *take_id));
            (
                Value::String(scene_id.clone()),
                scene.map_or(Value::Null, |scene| Value::String(scene.title.clone())),
                Value::String(take_id.clone()),
                take.map_or(Value::Null, |take| Value::String(take.name.clone())),
                Value::Null,
            )
        }
        Source::Cut { cut_id } => (
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::String(cut_id.clone()),
        ),
    };

    json!({
        "index": index,
        "id": occurrence.id,
        "scene_id": scene_id,
        "scene_title": scene_title,
        "take_id": take_id,
        "take_name": take_name,
        "nested_cut": nested_cut,
        "in_frame": occurrence.in_frame,
        "out_frame": occurrence.out_frame,
        "timing": timing_value(&occurrence.timing),
        "slot_frames": occurrence.slot_frames,
        "frames": frames,
        "stickies": stickies_where(project, |sticky| {
            matches!(&sticky.pinned_to, Pin::Occurrence { cut, id } if cut == cut_id && id == &occurrence.id)
        }),
    })
}

fn text_value(take: &Take) -> Value {
    let text = &take.body.text;
    json!({
        "voice": text.voice,
        "action": text.action,
        "production": text.production,
        "target": text.target,
        "continuity": text.continuity,
        "speaker": text.speaker,
        "persona": text.persona,
        "status": text.status,
    })
}

fn layer_value(layer: &Layer) -> Value {
    let mut value = json!({
        "id": layer.id,
        "x": layer.x,
        "y": layer.y,
        "width": layer.width,
        "height": layer.height,
        "opacity": layer.opacity,
        "hidden": layer.hidden,
        "label": layer.label,
        "extra": layer.extra,
    });
    let object = value.as_object_mut().expect("JSON object literal");
    match &layer.kind {
        LayerKind::Image { src, fit, crop } => {
            object.insert("type".into(), Value::String("image".into()));
            object.insert("src".into(), Value::String(src.clone()));
            object.insert(
                "fit".into(),
                serde_json::to_value(fit).expect("Fit always serializes"),
            );
            object.insert(
                "crop".into(),
                serde_json::to_value(crop).expect("optional Rect always serializes"),
            );
        }
        LayerKind::Text {
            text,
            font_size,
            weight,
            align,
            color,
        } => {
            object.insert("type".into(), Value::String("text".into()));
            object.insert("text".into(), Value::String(text.clone()));
            object.insert("font_size".into(), json!(font_size));
            object.insert("weight".into(), Value::String(weight.clone()));
            object.insert("align".into(), Value::String(align.clone()));
            object.insert("color".into(), Value::String(color.clone()));
        }
        LayerKind::Solid { fill } => {
            object.insert("type".into(), Value::String("solid".into()));
            object.insert("fill".into(), Value::String(fill.clone()));
        }
        LayerKind::Box => {
            object.insert(
                "type".into(),
                layer
                    .extra
                    .get("type")
                    .cloned()
                    .unwrap_or_else(|| Value::String("box".into())),
            );
        }
    }
    value
}

fn stickies_where(project: &Project, predicate: impl Fn(&Sticky) -> bool) -> Vec<Value> {
    project
        .stickies
        .iter()
        .filter(|sticky| !sticky.resolved && predicate(sticky))
        .map(sticky_value)
        .collect()
}

fn sticky_value(sticky: &Sticky) -> Value {
    json!({
        "id": sticky.id,
        "kind": sticky_kind_value(&sticky.kind),
        "author": author_value(&sticky.author),
        "text": sticky.text,
        "pinned_to": pin_value(&sticky.pinned_to),
        "resolved": sticky.resolved,
        "created": sticky.created,
    })
}

fn author_value(author: &Author) -> Value {
    match author {
        Author::Human => json!({ "who": "human" }),
        Author::Agent { name } => json!({ "who": "agent", "name": name }),
    }
}

fn sticky_kind_value(kind: &StickyKind) -> &'static str {
    match kind {
        StickyKind::Note => "note",
        StickyKind::Direction => "direction",
        StickyKind::Todo => "todo",
        StickyKind::Question => "question",
        StickyKind::Answer => "answer",
    }
}

fn pin_value(pin: &Pin) -> Value {
    match pin {
        Pin::None => json!({ "to": "none" }),
        Pin::Scene { id } => json!({ "to": "scene", "id": id }),
        Pin::Occurrence { cut, id } => json!({ "to": "occurrence", "cut": cut, "id": id }),
        Pin::Keyframe { scene, take, id } => {
            json!({ "to": "keyframe", "scene": scene, "take": take, "id": id })
        }
    }
}

fn timing_value(timing: &Timing) -> &'static str {
    match timing {
        Timing::Ripple => "ripple",
        Timing::Locked => "locked",
    }
}

fn review_status_value(status: &ReviewStatus) -> &'static str {
    match status {
        ReviewStatus::Unreviewed => "unreviewed",
        ReviewStatus::Approved => "approved",
        ReviewStatus::ChangesRequested => "changes-requested",
    }
}
