use crate::args::FrameImageArgs;
use crate::ops_api::{ApiError, FrameImage, frame_image};

pub fn run(args: FrameImageArgs) -> Result<serde_json::Value, ApiError> {
    frame_image(FrameImage {
        dir: args.dir,
        scene: args.scene,
        take: args.take,
        keyframe: args.keyframe,
        width: args.width,
        out: args.out,
    })
}
