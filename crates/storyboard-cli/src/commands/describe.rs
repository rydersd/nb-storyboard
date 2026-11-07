use std::path::PathBuf;

use serde_json::Value;

use crate::ops_api::{ApiError, describe_cut, describe_frame, describe_project, describe_scene};

pub fn project(dir: PathBuf) -> Result<Value, ApiError> {
    describe_project(&dir)
}
pub fn cut(dir: PathBuf, cut: Option<String>) -> Result<Value, ApiError> {
    describe_cut(&dir, cut.as_deref())
}
pub fn scene(dir: PathBuf, scene: String) -> Result<Value, ApiError> {
    describe_scene(&dir, &scene)
}
pub fn frame(
    dir: PathBuf,
    scene: String,
    take: String,
    keyframe: String,
) -> Result<Value, ApiError> {
    describe_frame(&dir, &scene, &take, &keyframe)
}
