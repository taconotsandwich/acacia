//! The `rmcp` [`ServerHandler`] behind every transport of this binary. It
//! advertises the seven tools of [`crate::tools`] and routes each call through
//! [`tools::call_tool`], so the SDK owns the protocol (handshake, framing,
//! version negotiation) while the tool semantics -- the render_frame image/text
//! split, editor failures as `isError` results rather than JSON-RPC errors --
//! stay where they are.

use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;

use crate::proxy::ShellProxy;
use crate::tools;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// One MCP server over one live editor.
///
/// Each call takes a connection of its own from [`ShellProxy`], so calls in
/// flight run side by side: a slow `render_frame` or edit holds up nothing but
/// itself, and the editor answers queries while its session thread works. A
/// call waiting on the editor parks its task rather than a thread, leaving the
/// service loop free to answer pings and notifications.
///
/// Cloning shares that one proxy and its idle connections. The HTTP transport
/// asks for a handler per session, and there is still only one editor behind
/// them all.
#[derive(Clone)]
pub struct EditorMcpServer {
    proxy: Arc<ShellProxy>,
}

impl EditorMcpServer {
    pub fn new(proxy: ShellProxy) -> Self {
        Self {
            proxy: Arc::new(proxy),
        }
    }
}

impl ServerHandler for EditorMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE)
            .with_server_info(Implementation::new(
                "acacia-editor-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::tool_list()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.into_owned();
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let request = match tools::build_request(&name, &arguments) {
            Ok(request) => request,
            Err(message) => {
                return Ok(CallToolResult::error(vec![ContentBlock::text(message)]).into());
            }
        };
        let operation = tools::call_tool(&self.proxy, &name, &request);
        // Poll cancellation and the deadline before the operation. Timeout's
        // inner-first polling could submit an expired edit when a connection
        // becomes ready together with the deadline.
        let result = tokio::select! {
            biased;
            _ = context.ct.cancelled() => return Ok(interrupted("cancelled")),
            _ = tokio::time::sleep(REQUEST_TIMEOUT) => return Ok(interrupted("timed out after 30 seconds")),
            result = operation => result,
        };
        Ok(result.into())
    }
}

fn interrupted(reason: &str) -> CallToolResponse {
    CallToolResult::error(vec![ContentBlock::text(format!(
        "editor request {reason}; execution of an in-flight edit is uncertain; request was not replayed"
    ))])
    .into()
}

#[cfg(test)]
#[path = "tests/server.rs"]
mod tests;
