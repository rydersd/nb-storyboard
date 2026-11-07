use std::collections::HashSet;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::de::Deserializer;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Cut, Issue, Keyframe, Layer, Occurrence, Pin, Position, Project, ReviewStatus, Scene, Source,
    Sticky, Take, Timing, Viewport, is_valid_id, validate,
};

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum TextField {
    Voice,
    Action,
    Production,
    Target,
    Continuity,
    Speaker,
    Persona,
    Status,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum KeyframeField {
    Title,
    Direction,
    Background,
    ReviewStatus,
    Time,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct OccurrencePatch {
    #[serde(default)]
    pub take_id: Option<String>,
    #[serde(default)]
    pub in_frame: Option<u64>,
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub out_frame: Option<Option<u64>>,
    #[serde(default)]
    pub timing: Option<Timing>,
    #[serde(default)]
    pub slot_frames: Option<u64>,
}

fn deserialize_double_option<'de, D>(deserializer: D) -> Result<Option<Option<u64>>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<u64>::deserialize(deserializer).map(Some)
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    SetProjectTitle {
        title: String,
    },
    AddScene {
        scene: Scene,
        position: Option<Position>,
        #[serde(default)]
        index: Option<usize>,
    },
    RemoveScene {
        scene_id: String,
    },
    SetSceneTitle {
        scene_id: String,
        title: String,
    },
    AddTake {
        scene_id: String,
        index: usize,
        take: Take,
    },
    DuplicateTake {
        scene_id: String,
        from_take: String,
        take_id: String,
        name: String,
    },
    RemoveTake {
        scene_id: String,
        take_id: String,
    },
    SetTakeText {
        scene_id: String,
        take_id: String,
        field: TextField,
        value: String,
    },
    SetTakeDuration {
        scene_id: String,
        take_id: String,
        duration: f64,
    },
    AddCut {
        cut: Cut,
        #[serde(default)]
        index: Option<usize>,
    },
    RemoveCut {
        cut_id: String,
    },
    RenameCut {
        cut_id: String,
        name: String,
    },
    SetRootCut {
        cut_id: String,
    },
    InsertOccurrence {
        cut_id: String,
        index: usize,
        #[cfg_attr(feature = "schema", schemars(with = "crate::OccurrenceWireSchema"))]
        occurrence: Occurrence,
    },
    RemoveOccurrence {
        cut_id: String,
        occurrence_id: String,
    },
    ReorderCut {
        cut_id: String,
        order: Vec<String>,
    },
    SetOccurrence {
        cut_id: String,
        occurrence_id: String,
        patch: OccurrencePatch,
    },
    AddKeyframe {
        scene_id: String,
        take_id: String,
        index: usize,
        keyframe: Keyframe,
    },
    RemoveKeyframe {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
    },
    SetKeyframeField {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        field: KeyframeField,
        value: Value,
    },
    AddLayer {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        index: usize,
        #[cfg_attr(feature = "schema", schemars(with = "crate::LayerWireSchema"))]
        layer: Layer,
    },
    RemoveLayer {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        layer_id: String,
    },
    SetLayer {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        layer_id: String,
        #[cfg_attr(feature = "schema", schemars(with = "crate::LayerPatchSchema"))]
        patch: Map<String, Value>,
    },
    RestoreLayer {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        #[cfg_attr(feature = "schema", schemars(with = "crate::LayerWireSchema"))]
        layer: Layer,
    },
    ReorderLayers {
        scene_id: String,
        take_id: String,
        keyframe_id: String,
        order: Vec<String>,
    },
    AddSticky {
        sticky: Sticky,
        #[serde(default)]
        index: Option<usize>,
    },
    SetSticky {
        sticky_id: String,
        patch: Map<String, Value>,
    },
    RestoreSticky {
        sticky: Sticky,
    },
    ResolveSticky {
        sticky_id: String,
        answer: Option<Sticky>,
    },
    RemoveSticky {
        sticky_id: String,
    },
    MoveNode {
        node_id: String,
        position: Position,
    },
    ClearNode {
        node_id: String,
    },
    SetViewport {
        viewport: Viewport,
    },
    Batch {
        ops: Vec<Op>,
    },
}

#[derive(Clone, PartialEq, Debug)]
pub enum OpError {
    NotFound(String),
    InUse { what: String, by: Vec<String> },
    Invalid(String),
    Validation(Vec<Issue>),
}

/// Applies an operation transactionally and returns an operation that exactly reverses it.
pub fn apply(project: &mut Project, op: &Op) -> Result<Op, OpError> {
    let mut next = project.clone();
    let inverse = apply_inner(&mut next, op, 1)?;
    validate(&next).map_err(OpError::Validation)?;
    *project = next;
    Ok(inverse)
}

fn apply_inner(project: &mut Project, op: &Op, batch_depth: usize) -> Result<Op, OpError> {
    match op {
        Op::SetProjectTitle { title } => {
            let old = std::mem::replace(&mut project.title, title.clone());
            Ok(Op::SetProjectTitle { title: old })
        }
        Op::AddScene {
            scene,
            position,
            index,
        } => {
            let index = insert_index(*index, project.scenes.len(), "scene")?;
            let previous_position = project.layout.positions.get(&scene.id).cloned();
            project.scenes.insert(index, scene.clone());
            if let Some(position) = position {
                project
                    .layout
                    .positions
                    .insert(scene.id.clone(), position.clone());
            }
            let mut following = Vec::new();
            if let Some(position) = previous_position {
                following.push(Op::MoveNode {
                    node_id: scene.id.clone(),
                    position,
                });
            }
            Ok(batch_with(
                Op::RemoveScene {
                    scene_id: scene.id.clone(),
                },
                following,
            ))
        }
        Op::RemoveScene { scene_id } => {
            let index = scene_index(project, scene_id)?;
            let by = users_of_scene(project, scene_id);
            if !by.is_empty() {
                return Err(OpError::InUse {
                    what: format!("scene/{scene_id}"),
                    by,
                });
            }
            let scene = project.scenes.remove(index);
            let position = project.layout.positions.remove(scene_id);
            let repins = unpin_stickies(project, |pin| {
                matches!(pin, Pin::Scene { id } if id == scene_id)
                    || matches!(pin, Pin::Keyframe { scene, .. } if scene == scene_id)
            })?;
            Ok(batch_with(
                Op::AddScene {
                    scene,
                    position,
                    index: Some(index),
                },
                repins,
            ))
        }
        Op::SetSceneTitle { scene_id, title } => {
            let scene = scene_mut(project, scene_id)?;
            let old = std::mem::replace(&mut scene.title, title.clone());
            Ok(Op::SetSceneTitle {
                scene_id: scene_id.clone(),
                title: old,
            })
        }
        Op::AddTake {
            scene_id,
            index,
            take,
        } => {
            let scene = scene_mut(project, scene_id)?;
            let index = insert_index(Some(*index), scene.takes.len(), "take")?;
            scene.takes.insert(index, take.clone());
            Ok(Op::RemoveTake {
                scene_id: scene_id.clone(),
                take_id: take.id.clone(),
            })
        }
        Op::DuplicateTake {
            scene_id,
            from_take,
            take_id,
            name,
        } => {
            let scene = scene_mut(project, scene_id)?;
            let from = scene
                .takes
                .iter()
                .find(|take| take.id == *from_take)
                .cloned()
                .ok_or_else(|| OpError::NotFound(format!("take/{scene_id}/{from_take}")))?;
            let take = Take {
                id: take_id.clone(),
                name: name.clone(),
                body: from.body,
            };
            scene.takes.push(take);
            Ok(Op::RemoveTake {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
            })
        }
        Op::RemoveTake { scene_id, take_id } => {
            let scene_index = scene_index(project, scene_id)?;
            let index = project.scenes[scene_index]
                .takes
                .iter()
                .position(|take| take.id == *take_id)
                .ok_or_else(|| OpError::NotFound(format!("take/{scene_id}/{take_id}")))?;
            let by = users_of_take(project, scene_id, take_id);
            if !by.is_empty() {
                return Err(OpError::InUse {
                    what: format!("take/{scene_id}/{take_id}"),
                    by,
                });
            }
            let take = project.scenes[scene_index].takes.remove(index);
            let repins = unpin_stickies(
                project,
                |pin| matches!(pin, Pin::Keyframe { scene, take, .. } if scene == scene_id && take == take_id),
            )?;
            Ok(batch_with(
                Op::AddTake {
                    scene_id: scene_id.clone(),
                    index,
                    take,
                },
                repins,
            ))
        }
        Op::SetTakeText {
            scene_id,
            take_id,
            field,
            value,
        } => {
            let text = &mut take_mut(project, scene_id, take_id)?.body.text;
            let slot = text_slot(text, field);
            let old = std::mem::replace(slot, value.clone());
            Ok(Op::SetTakeText {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                field: field.clone(),
                value: old,
            })
        }
        Op::SetTakeDuration {
            scene_id,
            take_id,
            duration,
        } => {
            let take = take_mut(project, scene_id, take_id)?;
            let old = std::mem::replace(&mut take.body.duration, *duration);
            Ok(Op::SetTakeDuration {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                duration: old,
            })
        }
        Op::AddCut { cut, index } => {
            for occurrence in &cut.items {
                ensure_occurrence_source(project, &cut.id, occurrence)?;
            }
            let index = insert_index(*index, project.cuts.len(), "cut")?;
            let previous_position = project.layout.positions.get(&cut.id).cloned();
            project.cuts.insert(index, cut.clone());
            let mut following = Vec::new();
            if let Some(position) = previous_position {
                following.push(Op::MoveNode {
                    node_id: cut.id.clone(),
                    position,
                });
            }
            Ok(batch_with(
                Op::RemoveCut {
                    cut_id: cut.id.clone(),
                },
                following,
            ))
        }
        Op::RemoveCut { cut_id } => {
            let index = cut_index(project, cut_id)?;
            if project.root_cut == *cut_id {
                return Err(OpError::InUse {
                    what: format!("cut/{cut_id}"),
                    by: vec!["project/root_cut".into()],
                });
            }
            let by = users_of_cut(project, cut_id);
            if !by.is_empty() {
                return Err(OpError::InUse {
                    what: format!("cut/{cut_id}"),
                    by,
                });
            }
            let cut = project.cuts.remove(index);
            let position = project.layout.positions.remove(cut_id);
            let repins = unpin_stickies(
                project,
                |pin| matches!(pin, Pin::Occurrence { cut, .. } if cut == cut_id),
            )?;
            let mut following = Vec::new();
            if let Some(position) = position {
                following.push(Op::MoveNode {
                    node_id: cut_id.clone(),
                    position,
                });
            }
            following.extend(repins);
            Ok(batch_with(
                Op::AddCut {
                    cut,
                    index: Some(index),
                },
                following,
            ))
        }
        Op::RenameCut { cut_id, name } => {
            let cut = cut_mut(project, cut_id)?;
            let old = std::mem::replace(&mut cut.name, name.clone());
            Ok(Op::RenameCut {
                cut_id: cut_id.clone(),
                name: old,
            })
        }
        Op::SetRootCut { cut_id } => {
            cut_index(project, cut_id)?;
            let old = std::mem::replace(&mut project.root_cut, cut_id.clone());
            Ok(Op::SetRootCut { cut_id: old })
        }
        Op::InsertOccurrence {
            cut_id,
            index,
            occurrence,
        } => {
            ensure_occurrence_source(project, cut_id, occurrence)?;
            let cut = cut_mut(project, cut_id)?;
            let index = insert_index(Some(*index), cut.items.len(), "occurrence")?;
            cut.items.insert(index, occurrence.clone());
            Ok(Op::RemoveOccurrence {
                cut_id: cut_id.clone(),
                occurrence_id: occurrence.id.clone(),
            })
        }
        Op::RemoveOccurrence {
            cut_id,
            occurrence_id,
        } => {
            let cut = cut_mut(project, cut_id)?;
            let index = cut
                .items
                .iter()
                .position(|item| item.id == *occurrence_id)
                .ok_or_else(|| OpError::NotFound(format!("occ/{cut_id}/{occurrence_id}")))?;
            let occurrence = cut.items.remove(index);
            let repins = unpin_stickies(
                project,
                |pin| matches!(pin, Pin::Occurrence { cut, id } if cut == cut_id && id == occurrence_id),
            )?;
            Ok(batch_with(
                Op::InsertOccurrence {
                    cut_id: cut_id.clone(),
                    index,
                    occurrence,
                },
                repins,
            ))
        }
        Op::ReorderCut { cut_id, order } => {
            let cut = cut_mut(project, cut_id)?;
            ensure_order(
                &cut.items
                    .iter()
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>(),
                order,
            )?;
            let old = cut.items.iter().map(|item| item.id.clone()).collect();
            let mut source = std::mem::take(&mut cut.items);
            let mut reordered = Vec::with_capacity(source.len());
            for id in order {
                let position = source
                    .iter()
                    .position(|item| item.id == *id)
                    .ok_or_else(|| {
                        OpError::Invalid("order references an unknown occurrence".into())
                    })?;
                reordered.push(source.remove(position));
            }
            cut.items = reordered;
            Ok(Op::ReorderCut {
                cut_id: cut_id.clone(),
                order: old,
            })
        }
        Op::SetOccurrence {
            cut_id,
            occurrence_id,
            patch,
        } => {
            let source = project
                .cuts
                .iter()
                .find(|cut| cut.id == *cut_id)
                .ok_or_else(|| OpError::NotFound(format!("cut/{cut_id}")))?
                .items
                .iter()
                .find(|item| item.id == *occurrence_id)
                .ok_or_else(|| OpError::NotFound(format!("occ/{cut_id}/{occurrence_id}")))?
                .source
                .clone();
            if let Some(next_take) = &patch.take_id {
                let Source::Scene { scene_id, .. } = source else {
                    return Err(OpError::Invalid(
                        "take_id may only be set on a scene occurrence".into(),
                    ));
                };
                let scene = project
                    .scenes
                    .iter()
                    .find(|scene| scene.id == scene_id)
                    .ok_or_else(|| OpError::NotFound(format!("scene/{scene_id}")))?;
                if !scene.takes.iter().any(|take| take.id == *next_take) {
                    return Err(OpError::NotFound(format!("take/{scene_id}/{next_take}")));
                }
            }
            let cut = cut_mut(project, cut_id)?;
            let occurrence = cut
                .items
                .iter_mut()
                .find(|item| item.id == *occurrence_id)
                .ok_or_else(|| OpError::NotFound(format!("occ/{cut_id}/{occurrence_id}")))?;
            let old = OccurrencePatch {
                take_id: match (&patch.take_id, &occurrence.source) {
                    (Some(_), Source::Scene { take_id, .. }) => Some(take_id.clone()),
                    _ => None,
                },
                in_frame: patch.in_frame.map(|_| occurrence.in_frame),
                out_frame: patch.out_frame.as_ref().map(|_| occurrence.out_frame),
                timing: patch.timing.as_ref().map(|_| occurrence.timing.clone()),
                slot_frames: patch.slot_frames.map(|_| occurrence.slot_frames),
            };
            if let Some(take) = &patch.take_id
                && let Source::Scene { take_id, .. } = &mut occurrence.source
            {
                *take_id = take.clone();
            }
            if let Some(in_frame) = patch.in_frame {
                occurrence.in_frame = in_frame;
            }
            if let Some(out_frame) = &patch.out_frame {
                occurrence.out_frame = *out_frame;
            }
            if let Some(timing) = &patch.timing {
                occurrence.timing = timing.clone();
            }
            if let Some(slot_frames) = patch.slot_frames {
                occurrence.slot_frames = slot_frames;
            }
            Ok(Op::SetOccurrence {
                cut_id: cut_id.clone(),
                occurrence_id: occurrence_id.clone(),
                patch: old,
            })
        }
        Op::AddKeyframe {
            scene_id,
            take_id,
            index,
            keyframe,
        } => {
            let take = take_mut(project, scene_id, take_id)?;
            let index = insert_index(Some(*index), take.body.keyframes.len(), "keyframe")?;
            take.body.keyframes.insert(index, keyframe.clone());
            Ok(Op::RemoveKeyframe {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe.id.clone(),
            })
        }
        Op::RemoveKeyframe {
            scene_id,
            take_id,
            keyframe_id,
        } => {
            let take = take_mut(project, scene_id, take_id)?;
            let index = take
                .body
                .keyframes
                .iter()
                .position(|keyframe| keyframe.id == *keyframe_id)
                .ok_or_else(|| {
                    OpError::NotFound(format!("kf/{scene_id}/{take_id}/{keyframe_id}"))
                })?;
            let keyframe = take.body.keyframes.remove(index);
            let repins = unpin_stickies(
                project,
                |pin| matches!(pin, Pin::Keyframe { scene, take, id } if scene == scene_id && take == take_id && id == keyframe_id),
            )?;
            Ok(batch_with(
                Op::AddKeyframe {
                    scene_id: scene_id.clone(),
                    take_id: take_id.clone(),
                    index,
                    keyframe,
                },
                repins,
            ))
        }
        Op::SetKeyframeField {
            scene_id,
            take_id,
            keyframe_id,
            field,
            value,
        } => {
            let keyframe = keyframe_mut(project, scene_id, take_id, keyframe_id)?;
            let old = match field {
                KeyframeField::Title => replace_json_string(&mut keyframe.title, value)?,
                KeyframeField::Direction => replace_json_string(&mut keyframe.direction, value)?,
                KeyframeField::Background => replace_json_string(&mut keyframe.background, value)?,
                KeyframeField::ReviewStatus => {
                    let next: ReviewStatus = serde_json::from_value(value.clone())
                        .map_err(|error| OpError::Invalid(error.to_string()))?;
                    serde_json::to_value(std::mem::replace(&mut keyframe.review_status, next))
                        .map_err(json_error)?
                }
                KeyframeField::Time => {
                    let next: f64 = serde_json::from_value(value.clone())
                        .map_err(|error| OpError::Invalid(error.to_string()))?;
                    serde_json::to_value(std::mem::replace(&mut keyframe.time, next))
                        .map_err(json_error)?
                }
            };
            Ok(Op::SetKeyframeField {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                field: field.clone(),
                value: old,
            })
        }
        Op::AddLayer {
            scene_id,
            take_id,
            keyframe_id,
            index,
            layer,
        } => {
            let keyframe = keyframe_mut(project, scene_id, take_id, keyframe_id)?;
            let index = insert_index(Some(*index), keyframe.layers.len(), "layer")?;
            keyframe.layers.insert(index, layer.clone());
            Ok(Op::RemoveLayer {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                layer_id: layer.id.clone(),
            })
        }
        Op::RemoveLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer_id,
        } => {
            let keyframe = keyframe_mut(project, scene_id, take_id, keyframe_id)?;
            let index = keyframe
                .layers
                .iter()
                .position(|layer| layer.id == *layer_id)
                .ok_or_else(|| {
                    OpError::NotFound(format!(
                        "kf/{scene_id}/{take_id}/{keyframe_id}/layer/{layer_id}"
                    ))
                })?;
            let layer = keyframe.layers.remove(index);
            Ok(Op::AddLayer {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                index,
                layer,
            })
        }
        Op::SetLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer_id,
            patch,
        } => {
            if patch.contains_key("id") {
                return Err(OpError::Invalid("layer id is not patchable".into()));
            }
            let layer = layer_mut(project, scene_id, take_id, keyframe_id, layer_id)?;
            let previous = serde_json::to_value(&*layer).map_err(json_error)?;
            let mut merged = object(previous.clone())?;
            merge_patch(&mut merged, patch);
            let replacement: Layer = serde_json::from_value(Value::Object(merged))
                .map_err(|error| OpError::Invalid(error.to_string()))?;
            *layer = replacement;
            let layer: Layer = serde_json::from_value(previous).map_err(json_error)?;
            Ok(Op::RestoreLayer {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                layer,
            })
        }
        Op::RestoreLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer,
        } => {
            let current = layer_mut(project, scene_id, take_id, keyframe_id, &layer.id)?;
            let old = std::mem::replace(current, layer.clone());
            Ok(Op::RestoreLayer {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                layer: old,
            })
        }
        Op::ReorderLayers {
            scene_id,
            take_id,
            keyframe_id,
            order,
        } => {
            let keyframe = keyframe_mut(project, scene_id, take_id, keyframe_id)?;
            ensure_order(
                &keyframe
                    .layers
                    .iter()
                    .map(|layer| layer.id.as_str())
                    .collect::<Vec<_>>(),
                order,
            )?;
            let old = keyframe
                .layers
                .iter()
                .map(|layer| layer.id.clone())
                .collect();
            let mut source = std::mem::take(&mut keyframe.layers);
            let mut reordered = Vec::with_capacity(source.len());
            for id in order {
                let position = source
                    .iter()
                    .position(|layer| layer.id == *id)
                    .ok_or_else(|| OpError::Invalid("order references an unknown layer".into()))?;
                reordered.push(source.remove(position));
            }
            keyframe.layers = reordered;
            Ok(Op::ReorderLayers {
                scene_id: scene_id.clone(),
                take_id: take_id.clone(),
                keyframe_id: keyframe_id.clone(),
                order: old,
            })
        }
        Op::AddSticky { sticky, index } => {
            let index = insert_index(*index, project.stickies.len(), "sticky")?;
            let previous_position = project.layout.positions.get(&sticky.id).cloned();
            project.stickies.insert(index, sticky.clone());
            let mut following = Vec::new();
            if let Some(position) = previous_position {
                following.push(Op::MoveNode {
                    node_id: sticky.id.clone(),
                    position,
                });
            }
            Ok(batch_with(
                Op::RemoveSticky {
                    sticky_id: sticky.id.clone(),
                },
                following,
            ))
        }
        Op::SetSticky { sticky_id, patch } => {
            if patch.contains_key("id") {
                return Err(OpError::Invalid("sticky id is not patchable".into()));
            }
            let sticky = sticky_mut(project, sticky_id)?;
            let previous = serde_json::to_value(&*sticky).map_err(json_error)?;
            let mut merged = object(previous.clone())?;
            merge_patch(&mut merged, patch);
            let replacement: Sticky = serde_json::from_value(Value::Object(merged))
                .map_err(|error| OpError::Invalid(error.to_string()))?;
            *sticky = replacement;
            let sticky: Sticky = serde_json::from_value(previous).map_err(json_error)?;
            Ok(Op::RestoreSticky { sticky })
        }
        Op::RestoreSticky { sticky } => {
            let current = sticky_mut(project, &sticky.id)?;
            let old = std::mem::replace(current, sticky.clone());
            Ok(Op::RestoreSticky { sticky: old })
        }
        Op::ResolveSticky { sticky_id, answer } => {
            let sticky = sticky_mut(project, sticky_id)?;
            let old_resolved = sticky.resolved;
            sticky.resolved = true;
            let mut inverse = vec![Op::SetSticky {
                sticky_id: sticky_id.clone(),
                patch: Map::from_iter([("resolved".into(), Value::Bool(old_resolved))]),
            }];
            if let Some(answer) = answer {
                if !matches!(answer.kind, crate::StickyKind::Answer) {
                    return Err(OpError::Invalid(
                        "resolved answers must have answer kind".into(),
                    ));
                }
                let previous_position = project.layout.positions.get(&answer.id).cloned();
                project.stickies.push(answer.clone());
                inverse.insert(
                    0,
                    Op::RemoveSticky {
                        sticky_id: answer.id.clone(),
                    },
                );
                if let Some(position) = previous_position {
                    inverse.insert(
                        1,
                        Op::MoveNode {
                            node_id: answer.id.clone(),
                            position,
                        },
                    );
                }
            }
            Ok(Op::Batch {
                ops: flatten_batches(inverse),
            })
        }
        Op::RemoveSticky { sticky_id } => {
            let index = project
                .stickies
                .iter()
                .position(|sticky| sticky.id == *sticky_id)
                .ok_or_else(|| OpError::NotFound(format!("sticky/{sticky_id}")))?;
            let sticky = project.stickies.remove(index);
            let position = project.layout.positions.remove(sticky_id);
            let mut following = Vec::new();
            if let Some(position) = position {
                following.push(Op::MoveNode {
                    node_id: sticky_id.clone(),
                    position,
                });
            }
            Ok(batch_with(
                Op::AddSticky {
                    sticky,
                    index: Some(index),
                },
                following,
            ))
        }
        Op::MoveNode { node_id, position } => {
            if !is_valid_id(node_id) {
                return Err(OpError::Invalid("layout node id must be valid".into()));
            }
            let old = project
                .layout
                .positions
                .insert(node_id.clone(), position.clone());
            Ok(match old {
                Some(position) => Op::MoveNode {
                    node_id: node_id.clone(),
                    position,
                },
                None => Op::ClearNode {
                    node_id: node_id.clone(),
                },
            })
        }
        Op::ClearNode { node_id } => {
            let position = project
                .layout
                .positions
                .remove(node_id)
                .ok_or_else(|| OpError::NotFound(format!("layout/{node_id}")))?;
            Ok(Op::MoveNode {
                node_id: node_id.clone(),
                position,
            })
        }
        Op::SetViewport { viewport } => {
            let old = std::mem::replace(&mut project.layout.viewport, viewport.clone());
            Ok(Op::SetViewport { viewport: old })
        }
        Op::Batch { ops } => {
            if batch_depth > 8 {
                return Err(OpError::Invalid("batch nesting may not exceed 8".into()));
            }
            let mut inverses = Vec::with_capacity(ops.len());
            for child in ops {
                inverses.push(apply_inner(project, child, batch_depth + 1)?);
            }
            inverses.reverse();
            Ok(Op::Batch {
                ops: flatten_batches(inverses),
            })
        }
    }
}

fn scene_index(project: &Project, id: &str) -> Result<usize, OpError> {
    project
        .scenes
        .iter()
        .position(|scene| scene.id == id)
        .ok_or_else(|| OpError::NotFound(format!("scene/{id}")))
}
fn cut_index(project: &Project, id: &str) -> Result<usize, OpError> {
    project
        .cuts
        .iter()
        .position(|cut| cut.id == id)
        .ok_or_else(|| OpError::NotFound(format!("cut/{id}")))
}
fn scene_mut<'a>(project: &'a mut Project, id: &str) -> Result<&'a mut Scene, OpError> {
    let index = scene_index(project, id)?;
    Ok(&mut project.scenes[index])
}
fn cut_mut<'a>(project: &'a mut Project, id: &str) -> Result<&'a mut Cut, OpError> {
    let index = cut_index(project, id)?;
    Ok(&mut project.cuts[index])
}
fn take_mut<'a>(
    project: &'a mut Project,
    scene_id: &str,
    take_id: &str,
) -> Result<&'a mut Take, OpError> {
    let scene = scene_mut(project, scene_id)?;
    scene
        .takes
        .iter_mut()
        .find(|take| take.id == take_id)
        .ok_or_else(|| OpError::NotFound(format!("take/{scene_id}/{take_id}")))
}
fn keyframe_mut<'a>(
    project: &'a mut Project,
    scene_id: &str,
    take_id: &str,
    keyframe_id: &str,
) -> Result<&'a mut Keyframe, OpError> {
    take_mut(project, scene_id, take_id)?
        .body
        .keyframes
        .iter_mut()
        .find(|keyframe| keyframe.id == keyframe_id)
        .ok_or_else(|| OpError::NotFound(format!("kf/{scene_id}/{take_id}/{keyframe_id}")))
}
fn layer_mut<'a>(
    project: &'a mut Project,
    scene_id: &str,
    take_id: &str,
    keyframe_id: &str,
    layer_id: &str,
) -> Result<&'a mut Layer, OpError> {
    keyframe_mut(project, scene_id, take_id, keyframe_id)?
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .ok_or_else(|| {
            OpError::NotFound(format!(
                "kf/{scene_id}/{take_id}/{keyframe_id}/layer/{layer_id}"
            ))
        })
}
fn sticky_mut<'a>(project: &'a mut Project, id: &str) -> Result<&'a mut Sticky, OpError> {
    project
        .stickies
        .iter_mut()
        .find(|sticky| sticky.id == id)
        .ok_or_else(|| OpError::NotFound(format!("sticky/{id}")))
}

fn ensure_occurrence_source(
    project: &Project,
    containing_cut_id: &str,
    occurrence: &Occurrence,
) -> Result<(), OpError> {
    match &occurrence.source {
        Source::Scene { scene_id, take_id } => {
            let scene = project
                .scenes
                .iter()
                .find(|scene| scene.id == *scene_id)
                .ok_or_else(|| OpError::NotFound(format!("scene/{scene_id}")))?;
            if scene.takes.iter().any(|take| take.id == *take_id) {
                Ok(())
            } else {
                Err(OpError::NotFound(format!("take/{scene_id}/{take_id}")))
            }
        }
        Source::Cut { cut_id } if cut_id == containing_cut_id => Ok(()),
        Source::Cut { cut_id } => cut_index(project, cut_id).map(|_| ()),
    }
}

fn insert_index(index: Option<usize>, len: usize, noun: &str) -> Result<usize, OpError> {
    let index = index.unwrap_or(len);
    if index <= len {
        Ok(index)
    } else {
        Err(OpError::Invalid(format!(
            "{noun} insertion index {index} is out of range"
        )))
    }
}
fn text_slot<'a>(text: &'a mut crate::TextFields, field: &TextField) -> &'a mut String {
    match field {
        TextField::Voice => &mut text.voice,
        TextField::Action => &mut text.action,
        TextField::Production => &mut text.production,
        TextField::Target => &mut text.target,
        TextField::Continuity => &mut text.continuity,
        TextField::Speaker => &mut text.speaker,
        TextField::Persona => &mut text.persona,
        TextField::Status => &mut text.status,
    }
}
fn users_of_scene(project: &Project, scene_id: &str) -> Vec<String> {
    project.cuts.iter().filter(|cut| cut.items.iter().any(|item| matches!(&item.source, Source::Scene { scene_id: source, .. } if source == scene_id))).map(|cut| cut.id.clone()).collect()
}
fn users_of_take(project: &Project, scene_id: &str, take_id: &str) -> Vec<String> {
    project.cuts.iter().filter(|cut| cut.items.iter().any(|item| matches!(&item.source, Source::Scene { scene_id: scene, take_id: take } if scene == scene_id && take == take_id))).map(|cut| cut.id.clone()).collect()
}
fn users_of_cut(project: &Project, cut_id: &str) -> Vec<String> {
    project
        .cuts
        .iter()
        .filter(|cut| {
            cut.items.iter().any(
                |item| matches!(&item.source, Source::Cut { cut_id: source } if source == cut_id),
            )
        })
        .map(|cut| cut.id.clone())
        .collect()
}

fn unpin_stickies(
    project: &mut Project,
    predicate: impl Fn(&Pin) -> bool,
) -> Result<Vec<Op>, OpError> {
    let mut inverses = Vec::new();
    for sticky in &mut project.stickies {
        if predicate(&sticky.pinned_to) {
            let old = sticky.clone();
            sticky.pinned_to = Pin::None;
            inverses.push(Op::RestoreSticky { sticky: old });
        }
    }
    Ok(inverses)
}

fn batch_with(first: Op, mut following: Vec<Op>) -> Op {
    let mut ops = vec![first];
    ops.append(&mut following);
    let mut ops = flatten_batches(ops);
    if ops.len() == 1 {
        ops.pop().expect("one operation remains")
    } else {
        Op::Batch { ops }
    }
}

fn flatten_batches(ops: Vec<Op>) -> Vec<Op> {
    let mut flattened = Vec::new();
    for op in ops {
        match op {
            Op::Batch { ops } => flattened.extend(flatten_batches(ops)),
            op => flattened.push(op),
        }
    }
    flattened
}
fn ensure_order(existing: &[&str], requested: &[String]) -> Result<(), OpError> {
    if existing.len() != requested.len() {
        return Err(OpError::Invalid(
            "order must contain every id exactly once".into(),
        ));
    }
    let requested_set: HashSet<&str> = requested.iter().map(String::as_str).collect();
    if requested_set.len() != requested.len()
        || !existing.iter().all(|id| requested_set.contains(id))
    {
        return Err(OpError::Invalid(
            "order must contain every id exactly once".into(),
        ));
    }
    Ok(())
}
fn json_error(error: serde_json::Error) -> OpError {
    OpError::Invalid(error.to_string())
}
fn object(value: Value) -> Result<Map<String, Value>, OpError> {
    match value {
        Value::Object(object) => Ok(object),
        _ => Err(OpError::Invalid(
            "serialized value was not an object".into(),
        )),
    }
}
fn merge_patch(target: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (key, value) in patch {
        target.insert(key.clone(), value.clone());
    }
}
fn replace_json_string(slot: &mut String, value: &Value) -> Result<Value, OpError> {
    let next: String = serde_json::from_value(value.clone())
        .map_err(|error| OpError::Invalid(error.to_string()))?;
    Ok(Value::String(std::mem::replace(slot, next)))
}
