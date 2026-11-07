use crate::Op;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Footprint(pub String);

pub fn overlaps(a: &[Footprint], b: &[Footprint]) -> bool {
    a.iter()
        .any(|left| b.iter().any(|right| path_overlaps(&left.0, &right.0)))
}

fn path_overlaps(left: &str, right: &str) -> bool {
    left == right
        || left
            .strip_prefix(right)
            .is_some_and(|suffix| suffix.starts_with('/'))
        || right
            .strip_prefix(left)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

pub fn footprints(op: &Op) -> Vec<Footprint> {
    use Op::*;
    let paths = match op {
        SetProjectTitle { .. } => vec!["project/title".into()],
        AddScene { scene, index, .. } => {
            let mut paths = vec![
                format!("scene/{}", scene.id),
                format!("layout/{}", scene.id),
                format!("take/{}", scene.id),
                format!("kf/{}", scene.id),
            ];
            if index.is_some() {
                paths.push("project/scenes/order".into());
            }
            paths
        }
        RemoveScene { scene_id } => vec![
            format!("scene/{scene_id}"),
            format!("layout/{scene_id}"),
            format!("take/{scene_id}"),
            format!("kf/{scene_id}"),
            "project/scenes/order".into(),
            "sticky".into(),
        ],
        SetSceneTitle { scene_id, .. } => vec![format!("scene/{scene_id}/title")],
        AddTake { scene_id, take, .. } => vec![
            format!("take/{scene_id}/{}", take.id),
            format!("kf/{scene_id}/{}", take.id),
            format!("scene/{scene_id}/takes/order"),
        ],
        DuplicateTake {
            scene_id,
            from_take,
            take_id,
            ..
        } => vec![
            format!("take/{scene_id}/{from_take}"),
            format!("take/{scene_id}/{take_id}"),
            format!("kf/{scene_id}/{from_take}"),
            format!("kf/{scene_id}/{take_id}"),
        ],
        RemoveTake { scene_id, take_id } => vec![
            format!("take/{scene_id}/{take_id}"),
            format!("kf/{scene_id}/{take_id}"),
            format!("scene/{scene_id}/takes/order"),
            "sticky".into(),
        ],
        SetTakeText {
            scene_id,
            take_id,
            field,
            ..
        } => vec![format!(
            "take/{scene_id}/{take_id}/text/{}",
            text_field(field)
        )],
        SetTakeDuration {
            scene_id, take_id, ..
        } => vec![format!("take/{scene_id}/{take_id}/duration")],
        AddCut { cut, index } => {
            let mut paths = vec![format!("cut/{}", cut.id), format!("occ/{}", cut.id)];
            if index.is_some() {
                paths.push("project/cuts/order".into());
            }
            paths
        }
        RemoveCut { cut_id } => vec![
            format!("cut/{cut_id}"),
            format!("occ/{cut_id}"),
            format!("layout/{cut_id}"),
            "project/cuts/order".into(),
            "sticky".into(),
        ],
        RenameCut { cut_id, .. } => vec![format!("cut/{cut_id}/name")],
        SetRootCut { cut_id } => vec!["project/root_cut".into(), format!("cut/{cut_id}")],
        InsertOccurrence {
            cut_id, occurrence, ..
        } => vec![
            format!("cut/{cut_id}/order"),
            format!("occ/{cut_id}/{}", occurrence.id),
        ],
        RemoveOccurrence {
            cut_id,
            occurrence_id,
        } => vec![
            format!("cut/{cut_id}/order"),
            format!("occ/{cut_id}/{occurrence_id}"),
            "sticky".into(),
        ],
        ReorderCut { cut_id, .. } => vec![format!("cut/{cut_id}/order")],
        SetOccurrence {
            cut_id,
            occurrence_id,
            ..
        } => vec![format!("occ/{cut_id}/{occurrence_id}")],
        AddKeyframe {
            scene_id,
            take_id,
            keyframe,
            ..
        } => vec![
            format!("kf/{scene_id}/{take_id}/{}", keyframe.id),
            format!("kf/{scene_id}/{take_id}/order"),
        ],
        RemoveKeyframe {
            scene_id,
            take_id,
            keyframe_id,
        } => vec![
            format!("kf/{scene_id}/{take_id}/{keyframe_id}"),
            format!("kf/{scene_id}/{take_id}/order"),
            "sticky".into(),
        ],
        SetKeyframeField {
            scene_id,
            take_id,
            keyframe_id,
            field,
            ..
        } => vec![format!(
            "kf/{scene_id}/{take_id}/{keyframe_id}/{}",
            keyframe_field(field)
        )],
        AddLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer,
            ..
        } => vec![
            format!("kf/{scene_id}/{take_id}/{keyframe_id}/layer/{}", layer.id),
            format!("kf/{scene_id}/{take_id}/{keyframe_id}/layer/order"),
        ],
        RemoveLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer_id,
        } => vec![
            format!("kf/{scene_id}/{take_id}/{keyframe_id}/layer/{layer_id}"),
            format!("kf/{scene_id}/{take_id}/{keyframe_id}/layer/order"),
        ],
        SetLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer_id,
            ..
        } => vec![format!(
            "kf/{scene_id}/{take_id}/{keyframe_id}/layer/{layer_id}"
        )],
        RestoreLayer {
            scene_id,
            take_id,
            keyframe_id,
            layer,
        } => vec![format!(
            "kf/{scene_id}/{take_id}/{keyframe_id}/layer/{}",
            layer.id
        )],
        ReorderLayers {
            scene_id,
            take_id,
            keyframe_id,
            ..
        } => vec![format!("kf/{scene_id}/{take_id}/{keyframe_id}/layer/order")],
        AddSticky { sticky, index } => {
            let mut paths = vec![format!("sticky/{}", sticky.id)];
            if index.is_some() {
                paths.push("project/stickies/order".into());
            }
            paths
        }
        SetSticky { sticky_id, .. } => vec![format!("sticky/{sticky_id}")],
        RestoreSticky { sticky } => vec![format!("sticky/{}", sticky.id)],
        RemoveSticky { sticky_id } => vec![
            format!("sticky/{sticky_id}"),
            format!("layout/{sticky_id}"),
            "project/stickies/order".into(),
        ],
        ResolveSticky { sticky_id, answer } => {
            let mut paths = vec![format!("sticky/{sticky_id}")];
            if let Some(answer) = answer {
                paths.push(format!("sticky/{}", answer.id));
            }
            paths
        }
        MoveNode { node_id, .. } => vec![format!("layout/{node_id}")],
        ClearNode { node_id } => vec![format!("layout/{node_id}")],
        SetViewport { .. } => vec!["layout/viewport".into()],
        Batch { ops } => ops
            .iter()
            .flat_map(footprints)
            .map(|footprint| footprint.0)
            .collect(),
    };
    paths.into_iter().map(Footprint).collect()
}

fn text_field(field: &crate::TextField) -> &'static str {
    match field {
        crate::TextField::Voice => "voice",
        crate::TextField::Action => "action",
        crate::TextField::Production => "production",
        crate::TextField::Target => "target",
        crate::TextField::Continuity => "continuity",
        crate::TextField::Speaker => "speaker",
        crate::TextField::Persona => "persona",
        crate::TextField::Status => "status",
    }
}
fn keyframe_field(field: &crate::KeyframeField) -> &'static str {
    match field {
        crate::KeyframeField::Title => "title",
        crate::KeyframeField::Direction => "direction",
        crate::KeyframeField::Background => "background",
        crate::KeyframeField::ReviewStatus => "review_status",
        crate::KeyframeField::Time => "time",
    }
}
