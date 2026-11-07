pub mod tools;

use std::path::Path;

use rmcp::ServiceExt;

use crate::ops_api::ApiError;

pub fn run(workspace: &Path) -> Result<(), ApiError> {
    let server = tools::StoryboardMcp::new(workspace)?;
    let runtime = tokio::runtime::Runtime::new()
        .map_err(|error| crate::ops_api::validation("mcp", error.to_string()))?;
    runtime.block_on(async move {
        let service = server
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|error| crate::ops_api::validation("mcp", error.to_string()))?;
        service
            .waiting()
            .await
            .map(|_| ())
            .map_err(|error| crate::ops_api::validation("mcp", error.to_string()))
    })
}
