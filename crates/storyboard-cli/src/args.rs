use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "storyboard",
    about = "JSON command surface for storyboard projects",
    version
)]
pub struct Cli {
    #[arg(long)]
    pub author: Option<String>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Clone, Default)]
pub struct WriteAuthor {
    #[arg(long)]
    pub author: Option<String>,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(about = "Create a storyboard project")]
    New(NewArgs),
    #[command(about = "Describe a project")]
    DescribeProject { dir: PathBuf },
    #[command(about = "Describe a cut")]
    DescribeCut {
        dir: PathBuf,
        #[arg(long)]
        cut: Option<String>,
    },
    #[command(about = "Describe a scene")]
    DescribeScene { dir: PathBuf, scene: String },
    #[command(about = "Describe a frame")]
    DescribeFrame {
        dir: PathBuf,
        scene: String,
        take: String,
        keyframe: String,
    },
    #[command(about = "Render a frame to a PNG")]
    FrameImage(FrameImageArgs),
    #[command(about = "List and filter sticky notes")]
    Stickies(StickiesArgs),
    #[command(about = "Show commit history")]
    History(HistoryArgs),
    #[command(about = "Apply a JSON operation list")]
    Apply(ApplyArgs),
    #[command(about = "Resequence cut occurrences")]
    Resequence(ResequenceArgs),
    #[command(about = "Swap a scene occurrence take")]
    SwapTake(SwapTakeArgs),
    #[command(about = "Insert a scene occurrence after an occurrence or start")]
    InsertSceneAfter(InsertSceneAfterArgs),
    #[command(about = "Remove an occurrence")]
    RemoveOccurrence(RemoveOccurrenceArgs),
    #[command(about = "Create a branch cut")]
    BranchCut(BranchCutArgs),
    #[command(about = "Set a take text field")]
    SetText(SetTextArgs),
    #[command(about = "Patch a layer")]
    SetLayer(SetLayerArgs),
    #[command(about = "Add a layer")]
    AddLayer(AddLayerArgs),
    #[command(about = "Remove a layer")]
    RemoveLayer(RemoveLayerArgs),
    #[command(about = "Duplicate a take")]
    DuplicateTake(DuplicateTakeArgs),
    #[command(about = "Add or resolve a sticky note")]
    Sticky {
        #[command(subcommand)]
        command: StickyCommand,
    },
    #[command(about = "List projects in a workspace")]
    ListProjects { workspace: PathBuf },
    #[command(about = "Run the storyboard MCP server on stdio")]
    Mcp { workspace: PathBuf },
}

#[derive(Args)]
pub struct FrameImageArgs {
    pub dir: PathBuf,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    #[arg(long, default_value_t = 960)]
    pub width: u32,
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Args)]
pub struct NewArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub title: String,
    #[arg(long, default_value_t = 24)]
    pub fps: u32,
    #[arg(long, default_value_t = 1440)]
    pub width: u32,
    #[arg(long, default_value_t = 900)]
    pub height: u32,
}

#[derive(Args)]
pub struct StickiesArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub kind: Option<String>,
    #[arg(long)]
    pub author: Option<String>,
    #[arg(long)]
    pub pin: Option<String>,
    #[arg(long, conflicts_with = "resolved")]
    pub unresolved: bool,
    #[arg(long, conflicts_with = "unresolved")]
    pub resolved: bool,
}

#[derive(Args)]
pub struct HistoryArgs {
    pub dir: PathBuf,
    #[arg(short = 'n', default_value_t = 20)]
    pub limit: usize,
    #[arg(long)]
    pub full: bool,
}

#[derive(Args)]
pub struct ApplyArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub ops: Option<PathBuf>,
    #[arg(long)]
    pub ops_json: Option<String>,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct ResequenceArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub cut: String,
    #[arg(required = true)]
    pub occurrences: Vec<String>,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct SwapTakeArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub cut: String,
    #[arg(long)]
    pub occurrence: String,
    #[arg(long)]
    pub take: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct InsertSceneAfterArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub cut: String,
    #[arg(long)]
    pub after: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct RemoveOccurrenceArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub cut: String,
    #[arg(long)]
    pub occurrence: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct BranchCutArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub from: String,
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub name: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct SetTextArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[arg(long)]
    pub field: String,
    #[arg(long, allow_hyphen_values = true)]
    pub value: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct SetLayerArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[arg(long)]
    pub keyframe: String,
    #[arg(long)]
    pub layer: String,
    #[arg(long)]
    pub patch: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct AddLayerArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[arg(long)]
    pub keyframe: String,
    #[arg(long)]
    pub index: usize,
    #[arg(long)]
    pub layer: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct RemoveLayerArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[arg(long)]
    pub keyframe: String,
    #[arg(long)]
    pub layer: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct DuplicateTakeArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long)]
    pub scene: String,
    #[arg(long)]
    pub take: String,
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub name: String,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Subcommand)]
pub enum StickyCommand {
    #[command(about = "Add a sticky note")]
    Add(StickyAddArgs),
    #[command(about = "Resolve a sticky note")]
    Resolve(StickyResolveArgs),
}

#[derive(Args)]
pub struct StickyAddArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    #[arg(long, allow_hyphen_values = true)]
    pub text: String,
    #[arg(long, default_value = "note")]
    pub kind: String,
    #[arg(long)]
    pub pin: Option<String>,
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    pub x: f64,
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    pub y: f64,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}

#[derive(Args)]
pub struct StickyResolveArgs {
    pub dir: PathBuf,
    #[arg(long)]
    pub base: String,
    pub id: String,
    #[arg(long, allow_hyphen_values = true)]
    pub answer: Option<String>,
    #[command(flatten)]
    pub write_author: WriteAuthor,
}
