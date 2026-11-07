use serde_json::Value;
use storyboard_core::Format;

use crate::args::NewArgs;
use crate::ops_api::{ApiError, NewProject, new_project};

pub fn run(args: NewArgs) -> Result<Value, ApiError> {
    new_project(NewProject {
        dir: args.dir,
        title: args.title,
        fps: args.fps,
        format: Format {
            width: args.width,
            height: args.height,
        },
    })
}
