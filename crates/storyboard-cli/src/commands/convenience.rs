use serde_json::{Map, Value};
use storyboard_core::{Author, Layer};

use crate::args::{
    AddLayerArgs, BranchCutArgs, DuplicateTakeArgs, InsertSceneAfterArgs, RemoveLayerArgs,
    RemoveOccurrenceArgs, ResequenceArgs, SetLayerArgs, SetTextArgs, SwapTakeArgs,
};
use crate::ops_api::{
    AddLayer, ApiError, BranchCut, DuplicateTake, InsertSceneAfter, RemoveLayer, RemoveOccurrence,
    Resequence, SetLayer, SetText, SwapTake, add_layer as add_layer_op,
    branch_cut as branch_cut_op, duplicate_take as duplicate_take_op,
    insert_scene_after as insert_scene_after_op, remove_layer as remove_layer_op,
    remove_occurrence as remove_occurrence_op, resequence as resequence_op,
    set_layer as set_layer_op, set_text as set_text_op, swap_take as swap_take_op,
};

pub fn resequence(args: ResequenceArgs, author: Author) -> Result<Value, ApiError> {
    resequence_op(Resequence {
        dir: args.dir,
        base: args.base,
        cut: args.cut,
        occurrences: args.occurrences,
        author,
    })
}

pub fn swap_take(args: SwapTakeArgs, author: Author) -> Result<Value, ApiError> {
    swap_take_op(SwapTake {
        dir: args.dir,
        base: args.base,
        cut: args.cut,
        occurrence: args.occurrence,
        take: args.take,
        author,
    })
}

pub fn insert_scene_after(args: InsertSceneAfterArgs, author: Author) -> Result<Value, ApiError> {
    insert_scene_after_op(InsertSceneAfter {
        dir: args.dir,
        base: args.base,
        cut: args.cut,
        after: args.after,
        scene: args.scene,
        take: args.take,
        author,
    })
}

pub fn remove_occurrence(args: RemoveOccurrenceArgs, author: Author) -> Result<Value, ApiError> {
    remove_occurrence_op(RemoveOccurrence {
        dir: args.dir,
        base: args.base,
        cut: args.cut,
        occurrence: args.occurrence,
        author,
    })
}

pub fn branch_cut(args: BranchCutArgs, author: Author) -> Result<Value, ApiError> {
    branch_cut_op(BranchCut {
        dir: args.dir,
        base: args.base,
        from: args.from,
        id: args.id,
        name: args.name,
        author,
    })
}

pub fn set_text(args: SetTextArgs, author: Author) -> Result<Value, ApiError> {
    let field = serde_json::from_value(Value::String(args.field))
        .map_err(|error| crate::ops_api::validation("field", error.to_string()))?;
    set_text_op(SetText {
        dir: args.dir,
        base: args.base,
        scene: args.scene,
        take: args.take,
        field,
        value: args.value,
        author,
    })
}

pub fn set_layer(args: SetLayerArgs, author: Author) -> Result<Value, ApiError> {
    let patch: Map<String, Value> = serde_json::from_str(&args.patch)
        .map_err(|error| crate::ops_api::validation("patch", error.to_string()))?;
    set_layer_op(SetLayer {
        dir: args.dir,
        base: args.base,
        scene: args.scene,
        take: args.take,
        keyframe: args.keyframe,
        layer: args.layer,
        patch,
        author,
    })
}

pub fn add_layer(args: AddLayerArgs, author: Author) -> Result<Value, ApiError> {
    let layer: Layer = serde_json::from_str(&args.layer)
        .map_err(|error| crate::ops_api::validation("layer", error.to_string()))?;
    add_layer_op(AddLayer {
        dir: args.dir,
        base: args.base,
        scene: args.scene,
        take: args.take,
        keyframe: args.keyframe,
        index: args.index,
        layer,
        author,
    })
}

pub fn remove_layer(args: RemoveLayerArgs, author: Author) -> Result<Value, ApiError> {
    remove_layer_op(RemoveLayer {
        dir: args.dir,
        base: args.base,
        scene: args.scene,
        take: args.take,
        keyframe: args.keyframe,
        layer: args.layer,
        author,
    })
}

pub fn duplicate_take(args: DuplicateTakeArgs, author: Author) -> Result<Value, ApiError> {
    duplicate_take_op(DuplicateTake {
        dir: args.dir,
        base: args.base,
        scene: args.scene,
        take: args.take,
        id: args.id,
        name: args.name,
        author,
    })
}
