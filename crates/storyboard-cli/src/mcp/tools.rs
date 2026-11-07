use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

use rmcp::{
    RoleServer, ServerHandler,
    handler::server::{
        tool::{ToolCallContext, ToolRouter},
        wrapper::Parameters,
    },
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        InitializeRequestParams, InitializeResult, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};
use storyboard_core::{Author, Layer, Op, StickyFilter, TextField};

use crate::ops_api::{
    AddLayer, AddSticky, ApiError, ApplyOps, BranchCut, DuplicateTake, InsertSceneAfter,
    RemoveLayer, RemoveOccurrence, Resequence, ResolveSticky, SetLayer, SetText, SwapTake,
    add_layer, add_sticky, apply_ops, branch_cut, describe_cut, describe_frame, describe_project,
    describe_scene, duplicate_take, history_for, insert_scene_after, map_api_error, parse_kind,
    parse_pin, remove_layer, remove_occurrence, resequence, resolve_sticky, set_layer, set_text,
    stickies, swap_take,
};
#[cfg(feature = "render")]
use crate::ops_api::{FrameImage, frame_image};

#[derive(Deserialize, JsonSchema)]
pub struct ProjectInput {
    pub project: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
pub struct CutInput {
    pub project: PathBuf,
    #[serde(default)]
    pub cut: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SceneInput {
    pub project: PathBuf,
    pub scene: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct FrameInput {
    pub project: PathBuf,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct FrameImageInput {
    pub project: PathBuf,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    #[serde(default = "default_width")]
    pub width: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextFieldInput {
    Voice,
    Action,
    Production,
    Target,
    Continuity,
    Speaker,
    Persona,
    Status,
}

impl From<TextFieldInput> for TextField {
    fn from(field: TextFieldInput) -> Self {
        match field {
            TextFieldInput::Voice => Self::Voice,
            TextFieldInput::Action => Self::Action,
            TextFieldInput::Production => Self::Production,
            TextFieldInput::Target => Self::Target,
            TextFieldInput::Continuity => Self::Continuity,
            TextFieldInput::Speaker => Self::Speaker,
            TextFieldInput::Persona => Self::Persona,
            TextFieldInput::Status => Self::Status,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
pub struct StickiesInput {
    pub project: PathBuf,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[schemars(
        description = "Sticky pins use scene:S, occurrence:CUT/O, keyframe:S/T/K, or none."
    )]
    #[serde(default)]
    pub pin: Option<String>,
    #[serde(default)]
    pub resolved: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
pub struct HistoryInput {
    pub project: PathBuf,
    #[serde(default = "default_history_limit")]
    pub limit: usize,
    #[serde(default)]
    pub full: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct ApplyInput {
    pub project: PathBuf,
    pub base_version: String,
    #[schemars(description = "Operation objects to apply in order.")]
    pub ops: Vec<Op>,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct ResequenceInput {
    pub project: PathBuf,
    pub base_version: String,
    pub cut: String,
    pub occurrences: Vec<String>,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SwapTakeInput {
    pub project: PathBuf,
    pub base_version: String,
    pub cut: String,
    pub occurrence: String,
    pub take: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct InsertSceneAfterInput {
    pub project: PathBuf,
    pub base_version: String,
    pub cut: String,
    pub after: String,
    pub scene: String,
    pub take: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct RemoveOccurrenceInput {
    pub project: PathBuf,
    pub base_version: String,
    pub cut: String,
    pub occurrence: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct BranchCutInput {
    pub project: PathBuf,
    pub base_version: String,
    pub from: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SetTextInput {
    pub project: PathBuf,
    pub base_version: String,
    pub scene: String,
    pub take: String,
    #[schemars(description = "Take text field to change.")]
    pub field: TextFieldInput,
    pub value: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SetLayerInput {
    pub project: PathBuf,
    pub base_version: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub layer: String,
    #[schemars(
        description = "Partial layer fields to replace.",
        with = "storyboard_core::LayerPatchSchema"
    )]
    pub patch: Map<String, Value>,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct AddLayerInput {
    pub project: PathBuf,
    pub base_version: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub index: usize,
    #[schemars(
        description = "Complete layer object to insert.",
        with = "storyboard_core::LayerWireSchema"
    )]
    pub layer: Layer,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct RemoveLayerInput {
    pub project: PathBuf,
    pub base_version: String,
    pub scene: String,
    pub take: String,
    pub keyframe: String,
    pub layer: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct DuplicateTakeInput {
    pub project: PathBuf,
    pub base_version: String,
    pub scene: String,
    pub take: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct AddStickyInput {
    pub project: PathBuf,
    pub base_version: String,
    pub text: String,
    #[serde(default = "default_sticky_kind")]
    pub kind: String,
    #[schemars(
        description = "Sticky pins use scene:S, occurrence:CUT/O, keyframe:S/T/K, or none."
    )]
    #[serde(default)]
    pub pin: Option<String>,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub author_name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct ResolveStickyInput {
    pub project: PathBuf,
    pub base_version: String,
    pub id: String,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub author_name: Option<String>,
}

pub struct StoryboardMcp {
    workspace: PathBuf,
    workspace_source: PathBuf,
    tool_router: ToolRouter<Self>,
    client_name: RwLock<String>,
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for StoryboardMcp {
    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, rmcp::ErrorData> {
        let candidate = request.client_info.name.to_lowercase();
        let name = if agent(candidate.clone()).is_ok() {
            candidate
        } else {
            "agent".into()
        };
        if let Ok(mut stored) = self.client_name.write() {
            *stored = name;
        }
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let response = self
            .tool_router
            .call(ToolCallContext::new(self, request, context))
            .await?;
        Ok(rewrite_argument_error(response))
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("storyboard", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Use apply for set_keyframe_field, trim and timing changes, new scenes, new keyframes, layer reorder, and nesting a cut. Sticky pins use scene:S, occurrence:CUT/O, keyframe:S/T/K, or none.",
            )
    }
}

#[tool_router(router = tool_router)]
impl StoryboardMcp {
    pub fn new(workspace: &Path) -> Result<Self, ApiError> {
        let workspace_source = workspace
            .canonicalize()
            .map_err(|_| ApiError::NotFound(format!("workspace/{}", workspace.display())))?;
        let workspace = if workspace_source.is_dir() {
            workspace_source.clone()
        } else {
            workspace_source
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| ApiError::NotFound(format!("workspace/{}", workspace.display())))?
        };
        Ok(Self {
            workspace,
            workspace_source,
            tool_router: Self::tool_router(),
            client_name: RwLock::new("agent".into()),
        })
    }

    #[tool(description = "List projects in this workspace.")]
    async fn list_projects(&self) -> Result<String, String> {
        let workspace = self.workspace.clone();
        let workspace_source = self.workspace_source.clone();
        let result =
            tokio::task::spawn_blocking(move || workspace_projects(&workspace_source, &workspace))
                .await
                .map_err(|error| {
                    error_text(ApiError::Store(Box::new(storyboard_store::StoreError::Io(
                        std::io::Error::other(error.to_string()),
                    ))))
                })?;
        text(result)
    }

    #[tool(description = "Read a project summary and its current version.")]
    async fn describe_project(
        &self,
        Parameters(input): Parameters<ProjectInput>,
    ) -> Result<String, String> {
        text(describe_project(&self.project(input.project)?))
    }

    #[tool(description = "Read a cut and its current version.")]
    async fn describe_cut(
        &self,
        Parameters(input): Parameters<CutInput>,
    ) -> Result<String, String> {
        let project = self.project(input.project)?;
        text(describe_cut(&project, input.cut.as_deref()))
    }

    #[tool(description = "Read a scene and its current version.")]
    async fn describe_scene(
        &self,
        Parameters(input): Parameters<SceneInput>,
    ) -> Result<String, String> {
        text(describe_scene(&self.project(input.project)?, &input.scene))
    }

    #[tool(description = "Read a frame and its current version.")]
    async fn describe_frame(
        &self,
        Parameters(input): Parameters<FrameInput>,
    ) -> Result<String, String> {
        text(describe_frame(
            &self.project(input.project)?,
            &input.scene,
            &input.take,
            &input.keyframe,
        ))
    }

    #[tool(description = "Render a frame PNG under the project cache for the model to read.")]
    async fn frame_image(
        &self,
        Parameters(input): Parameters<FrameImageInput>,
    ) -> Result<String, String> {
        #[cfg(feature = "render")]
        {
            let request = FrameImage {
                dir: self.project(input.project)?,
                scene: input.scene,
                take: input.take,
                keyframe: input.keyframe,
                width: input.width,
                out: None,
            };
            let result = tokio::task::spawn_blocking(move || frame_image(request))
                .await
                .map_err(|error| error_text(ApiError::Render(error.to_string())))?;
            text(result)
        }
        #[cfg(not(feature = "render"))]
        {
            let _ = input;
            Err(error_text(ApiError::Render(
                "render feature is disabled".into(),
            )))
        }
    }

    #[tool(description = "Read filtered sticky notes for a project.")]
    async fn stickies(
        &self,
        Parameters(input): Parameters<StickiesInput>,
    ) -> Result<String, String> {
        let author = input
            .author
            .map(crate::ops_api::parse_author)
            .transpose()
            .map_err(error_text)?;
        let pin = input
            .pin
            .map(|pin| parse_pin(Some(pin)))
            .transpose()
            .map_err(error_text)?;
        text(stickies(
            &self.project(input.project)?,
            StickyFilter {
                kind: parse_kind(input.kind).map_err(error_text)?,
                author,
                pinned: pin,
                resolved: input.resolved,
            },
        ))
    }

    #[tool(description = "Read recent project commit history.")]
    async fn history(&self, Parameters(input): Parameters<HistoryInput>) -> Result<String, String> {
        text(history_for(
            &self.project(input.project)?,
            input.limit,
            input.full,
        ))
    }

    #[tool(description = "Apply operations; writes need base_version from the last read.")]
    async fn apply(&self, Parameters(input): Parameters<ApplyInput>) -> Result<String, String> {
        text(apply_ops(ApplyOps {
            dir: self.project(input.project)?,
            base: input.base_version,
            ops: input.ops,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Resequence a cut; writes need base_version from the last read.")]
    async fn resequence(
        &self,
        Parameters(input): Parameters<ResequenceInput>,
    ) -> Result<String, String> {
        text(resequence(Resequence {
            dir: self.project(input.project)?,
            base: input.base_version,
            cut: input.cut,
            occurrences: input.occurrences,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Swap an occurrence take; writes need base_version from the last read.")]
    async fn swap_take(
        &self,
        Parameters(input): Parameters<SwapTakeInput>,
    ) -> Result<String, String> {
        text(swap_take(SwapTake {
            dir: self.project(input.project)?,
            base: input.base_version,
            cut: input.cut,
            occurrence: input.occurrence,
            take: input.take,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Insert a scene occurrence; writes need base_version from the last read.")]
    async fn insert_scene_after(
        &self,
        Parameters(input): Parameters<InsertSceneAfterInput>,
    ) -> Result<String, String> {
        text(insert_scene_after(InsertSceneAfter {
            dir: self.project(input.project)?,
            base: input.base_version,
            cut: input.cut,
            after: input.after,
            scene: input.scene,
            take: input.take,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Remove an occurrence; writes need base_version from the last read.")]
    async fn remove_occurrence(
        &self,
        Parameters(input): Parameters<RemoveOccurrenceInput>,
    ) -> Result<String, String> {
        text(remove_occurrence(RemoveOccurrence {
            dir: self.project(input.project)?,
            base: input.base_version,
            cut: input.cut,
            occurrence: input.occurrence,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Create a branch cut; writes need base_version from the last read.")]
    async fn branch_cut(
        &self,
        Parameters(input): Parameters<BranchCutInput>,
    ) -> Result<String, String> {
        text(branch_cut(BranchCut {
            dir: self.project(input.project)?,
            base: input.base_version,
            from: input.from,
            id: input.id,
            name: input.name,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Set take text; writes need base_version from the last read.")]
    async fn set_text(
        &self,
        Parameters(input): Parameters<SetTextInput>,
    ) -> Result<String, String> {
        text(set_text(SetText {
            dir: self.project(input.project)?,
            base: input.base_version,
            scene: input.scene,
            take: input.take,
            field: input.field.into(),
            value: input.value,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Patch a frame layer; writes need base_version from the last read.")]
    async fn set_layer(
        &self,
        Parameters(input): Parameters<SetLayerInput>,
    ) -> Result<String, String> {
        text(set_layer(SetLayer {
            dir: self.project(input.project)?,
            base: input.base_version,
            scene: input.scene,
            take: input.take,
            keyframe: input.keyframe,
            layer: input.layer,
            patch: input.patch,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Add a frame layer; writes need base_version from the last read.")]
    async fn add_layer(
        &self,
        Parameters(input): Parameters<AddLayerInput>,
    ) -> Result<String, String> {
        text(add_layer(AddLayer {
            dir: self.project(input.project)?,
            base: input.base_version,
            scene: input.scene,
            take: input.take,
            keyframe: input.keyframe,
            index: input.index,
            layer: input.layer,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Remove a frame layer; writes need base_version from the last read.")]
    async fn remove_layer(
        &self,
        Parameters(input): Parameters<RemoveLayerInput>,
    ) -> Result<String, String> {
        text(remove_layer(RemoveLayer {
            dir: self.project(input.project)?,
            base: input.base_version,
            scene: input.scene,
            take: input.take,
            keyframe: input.keyframe,
            layer: input.layer,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Duplicate a take; writes need base_version from the last read.")]
    async fn duplicate_take(
        &self,
        Parameters(input): Parameters<DuplicateTakeInput>,
    ) -> Result<String, String> {
        text(duplicate_take(DuplicateTake {
            dir: self.project(input.project)?,
            base: input.base_version,
            scene: input.scene,
            take: input.take,
            id: input.id,
            name: input.name,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Add a sticky note; writes need base_version from the last read.")]
    async fn add_sticky(
        &self,
        Parameters(input): Parameters<AddStickyInput>,
    ) -> Result<String, String> {
        let kind = parse_kind(Some(input.kind))
            .map_err(error_text)?
            .ok_or_else(|| {
                error_text(crate::ops_api::validation(
                    "kind",
                    "sticky kind is required",
                ))
            })?;
        text(add_sticky(AddSticky {
            dir: self.project(input.project)?,
            base: input.base_version,
            text: input.text,
            kind,
            pin: parse_pin(input.pin).map_err(error_text)?,
            x: input.x,
            y: input.y,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    #[tool(description = "Resolve a sticky note; writes need base_version from the last read.")]
    async fn resolve_sticky(
        &self,
        Parameters(input): Parameters<ResolveStickyInput>,
    ) -> Result<String, String> {
        text(resolve_sticky(ResolveSticky {
            dir: self.project(input.project)?,
            base: input.base_version,
            id: input.id,
            answer: input.answer,
            author: self.agent(input.author_name).map_err(error_text)?,
        }))
    }

    fn project(&self, project: PathBuf) -> Result<PathBuf, String> {
        let requested = project.clone();
        let project = if project.is_absolute() {
            project
        } else {
            self.workspace.join(project)
        };
        let project = project.canonicalize().map_err(|_| {
            error_text(ApiError::NotFound(format!(
                "project/{}",
                requested.display()
            )))
        })?;
        if project.starts_with(&self.workspace) {
            Ok(project)
        } else {
            Err(error_text(ApiError::NotFound(format!(
                "project/{}",
                requested.display()
            ))))
        }
    }

    fn agent(&self, name: Option<String>) -> Result<Author, ApiError> {
        let name = match name {
            Some(name) => name,
            None => self
                .client_name
                .read()
                .map(|name| name.clone())
                .unwrap_or_else(|_| "agent".into()),
        };
        agent(name)
    }
}

fn workspace_projects(workspace_source: &Path, root: &Path) -> Result<Value, ApiError> {
    let mut workspace = storyboard_store::open_workspace(workspace_source)?;
    workspace.projects.retain(|project| {
        project
            .canonicalize()
            .is_ok_and(|project| project.starts_with(root))
    });
    serde_json::to_value(storyboard_store::index(&workspace))
        .map_err(|error| crate::ops_api::validation("response", error.to_string()))
}

fn rewrite_argument_error(response: CallToolResponse) -> CallToolResponse {
    let message = match &response {
        CallToolResponse::Complete(result) if result.is_error == Some(true) => result
            .content
            .first()
            .and_then(|content| content.as_text())
            .map(|text| text.text.clone()),
        _ => None,
    };
    match message {
        Some(message) if message.starts_with("failed to deserialize parameters:") => {
            CallToolResult::error(vec![ContentBlock::text(error_text(
                crate::ops_api::validation("arguments", message),
            ))])
            .into()
        }
        _ => response,
    }
}

fn text(result: Result<Value, ApiError>) -> Result<String, String> {
    result.map(|value| value.to_string()).map_err(error_text)
}

fn error_text(error: ApiError) -> String {
    map_api_error(error).body.to_string()
}

fn agent(name: String) -> Result<Author, ApiError> {
    crate::ops_api::parse_author(format!("agent:{name}"))
}

fn default_history_limit() -> usize {
    20
}

fn default_sticky_kind() -> String {
    "note".into()
}

fn default_width() -> u32 {
    960
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{ApiError, error_text};

    #[tokio::test]
    async fn render_join_error_is_render_error() {
        let error = tokio::task::spawn_blocking(|| panic!("render worker panic"))
            .await
            .expect_err("render worker panic must join as an error");
        let error: Value = serde_json::from_str(&error_text(ApiError::Render(error.to_string())))
            .expect("render error JSON");
        assert_eq!(error["error"]["kind"], "render");
    }
}
