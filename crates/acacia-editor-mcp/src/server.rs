//! The `rmcp` [`ServerHandler`] behind every transport of this binary. It
//! advertises the seven tools of [`crate::tools`] and routes each call through
//! [`tools::call_tool`], so the SDK owns the protocol (handshake, framing,
//! version negotiation) while the tool semantics -- the render_frame image/text
//! split, editor failures as `isError` results rather than JSON-RPC errors --
//! stay where they are.

use std::sync::{Arc, Mutex};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerInfo, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;

use crate::proxy::ShellProxy;
use crate::tools;

/// One MCP server over one live editor.
///
/// [`ShellProxy`] does blocking I/O on the control socket and holds a single
/// connection, so it sits behind a `std::sync::Mutex` and every tool call runs
/// on tokio's blocking pool: the service loop stays free to answer pings and
/// notifications while a `render_frame` waits on the editor, and concurrent
/// calls queue on the mutex instead of interleaving on the socket.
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
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let proxy = Arc::clone(&self.proxy);
        let name = request.name.into_owned();
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let result = tokio::task::spawn_blocking(move || {
            // A poisoned lock only records that an earlier call panicked; the
            // proxy has no invariant a panic can break, so keep using it.
            let mut proxy = proxy
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            tools::call_tool(&mut proxy, &name, &arguments)
        })
        .await
        .map_err(|err| {
            ErrorData::internal_error(format!("tool call did not complete: {err}"), None)
        })?;
        let result: CallToolResult = serde_json::from_value(result).map_err(|err| {
            ErrorData::internal_error(format!("tool result is not a CallToolResult: {err}"), None)
        })?;
        Ok(result.into())
    }
}

/// [`tools::tool_list`] as the SDK types it. The list already is JSON in the
/// MCP `Tool` shape, so deserialising it is the whole bridge and the
/// registry-generated `inputSchema` objects reach the wire unchanged.
fn advertised_tools() -> Result<Vec<Tool>, ErrorData> {
    serde_json::from_value(tools::tool_list()).map_err(|err| {
        ErrorData::internal_error(format!("tool list is not a list of MCP tools: {err}"), None)
    })
}
