pub mod apply;
pub mod convenience;
pub mod describe;
#[cfg(feature = "render")]
pub mod frame_image;
pub mod history;
pub mod new;
pub mod stickies;

use serde_json::Value;
use storyboard_core::Author;

use crate::args::Command;
use crate::ops_api::{ApiError, parse_author};

pub fn run(command: Command, author: Option<String>) -> Result<Value, ApiError> {
    match command {
        Command::New(args) => new::run(args),
        Command::DescribeProject { dir } => describe::project(dir),
        Command::DescribeCut { dir, cut } => describe::cut(dir, cut),
        Command::DescribeScene { dir, scene } => describe::scene(dir, scene),
        Command::DescribeFrame {
            dir,
            scene,
            take,
            keyframe,
        } => describe::frame(dir, scene, take, keyframe),
        #[cfg(feature = "render")]
        Command::FrameImage(args) => frame_image::run(args),
        #[cfg(not(feature = "render"))]
        Command::FrameImage(_) => Err(ApiError::Render("render feature is disabled".into())),
        Command::Stickies(args) => stickies::list(args),
        Command::History(args) => history::run(args),
        Command::Apply(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            apply::run(args, author)
        }
        Command::Resequence(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::resequence(args, author)
        }
        Command::SwapTake(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::swap_take(args, author)
        }
        Command::InsertSceneAfter(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::insert_scene_after(args, author)
        }
        Command::RemoveOccurrence(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::remove_occurrence(args, author)
        }
        Command::BranchCut(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::branch_cut(args, author)
        }
        Command::SetText(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::set_text(args, author)
        }
        Command::SetLayer(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::set_layer(args, author)
        }
        Command::AddLayer(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::add_layer(args, author)
        }
        Command::RemoveLayer(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::remove_layer(args, author)
        }
        Command::DuplicateTake(args) => {
            let author = write_author(args.write_author.author.clone(), author)?;
            convenience::duplicate_take(args, author)
        }
        Command::Sticky { command } => stickies::write(command, author),
        Command::ListProjects { workspace } => crate::ops_api::list_projects(&workspace),
        Command::Mcp { .. } => Err(crate::ops_api::validation(
            "mcp",
            "MCP is dispatched by the process entrypoint",
        )),
    }
}

pub(crate) fn write_author(
    value: Option<String>,
    default: Option<String>,
) -> Result<Author, ApiError> {
    parse_author(value.or(default).unwrap_or_else(|| "human".into()))
}
