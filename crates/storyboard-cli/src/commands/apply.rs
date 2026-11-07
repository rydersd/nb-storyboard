use std::fs;

use serde_json::Value;
use storyboard_core::{Author, Op};

use crate::args::ApplyArgs;
use crate::ops_api::{ApiError, ApplyOps, apply_ops};

pub fn run(args: ApplyArgs, author: Author) -> Result<Value, ApiError> {
    let text = match (args.ops, args.ops_json) {
        (Some(path), None) => fs::read_to_string(&path).map_err(|error| {
            crate::ops_api::validation("ops", format!("cannot read {}: {error}", path.display()))
        })?,
        (None, Some(ops)) => ops,
        _ => {
            return Err(crate::ops_api::validation(
                "ops",
                "provide exactly one of --ops or --ops-json",
            ));
        }
    };
    let ops: Vec<Op> = serde_json::from_str(&text)
        .map_err(|error| crate::ops_api::validation("ops", error.to_string()))?;
    apply_ops(ApplyOps {
        dir: args.dir,
        base: args.base,
        ops,
        author,
    })
}
