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
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerInfo, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::proxy::ShellProxy;
use crate::tools;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// One MCP server over one live editor.
///
/// [`ShellProxy`] holds a single connection and one request owns it for a whole
/// round trip, so it sits behind an async mutex: concurrent calls queue there
/// instead of interleaving on the socket, and a call waiting on the editor
/// parks its task rather than a thread, leaving the service loop free to answer
/// pings and notifications while a `render_frame` is in flight.
///
/// Cloning shares that one proxy rather than opening a second connection. The
/// HTTP transport asks for a handler per session, and there is still only one
/// editor behind them all, so every session queues on the same mutex.
#[derive(Clone)]
pub struct EditorMcpServer {
    proxy: Arc<Mutex<ShellProxy>>,
}

impl EditorMcpServer {
    pub fn new(proxy: ShellProxy) -> Self {
        Self {
            proxy: Arc::new(Mutex::new(proxy)),
        }
    }
}

impl ServerHandler for EditorMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("acacia-editor-mcp", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        advertised_tools().map(ListToolsResult::with_all_items)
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
                return Ok(CallToolResult::error(vec![ContentBlock::text(message)]).into())
            }
        };
        let operation = async {
            let mut proxy = self.proxy.lock().await;
            tools::call_tool(&mut proxy, &name, &request).await
        };
        // Poll cancellation and the deadline before the operation. Timeout's
        // inner-first polling could submit an expired edit when the mutex and
        // cached connection become ready together with the deadline.
        let result = tokio::select! {
            biased;
            _ = context.ct.cancelled() => return Ok(interrupted("cancelled")),
            _ = tokio::time::sleep(REQUEST_TIMEOUT) => return Ok(interrupted("timed out after 30 seconds")),
            result = operation => result,
        };
        let result: CallToolResult = serde_json::from_value(result).map_err(|err| {
            ErrorData::internal_error(format!("tool result is not a CallToolResult: {err}"), None)
        })?;
        Ok(result.into())
    }
}

fn interrupted(reason: &str) -> CallToolResponse {
    CallToolResult::error(vec![ContentBlock::text(format!(
        "editor request {reason}; execution of an in-flight edit is uncertain; request was not replayed"
    ))])
    .into()
}

/// [`tools::tool_list`] as the SDK types it. The list already is JSON in the
/// MCP `Tool` shape, so deserialising it is the whole bridge and the
/// registry-generated `inputSchema` objects reach the wire unchanged.
fn advertised_tools() -> Result<Vec<Tool>, ErrorData> {
    serde_json::from_value(tools::tool_list()).map_err(|err| {
        ErrorData::internal_error(format!("tool list is not a list of MCP tools: {err}"), None)
    })
}

#[cfg(test)]
#[path = "tests/server.rs"]
mod tests;
