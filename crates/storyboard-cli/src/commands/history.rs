use serde_json::Value;

use crate::args::HistoryArgs;
use crate::ops_api::{ApiError, history_for};

pub fn run(args: HistoryArgs) -> Result<Value, ApiError> {
    history_for(&args.dir, args.limit, args.full)
}
