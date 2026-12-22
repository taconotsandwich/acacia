//! The `rmcp` [`ServerHandler`] behind every transport of this server. It
//! advertises the three tools of [`crate::tools`] and routes each call through
//! [`tools::call_tool`], so the SDK owns the protocol (handshake, framing,
//! version negotiation) while the tool semantics -- image payloads as image
//! content, editor failures as `isError` results rather than JSON-RPC errors --
//! stay where they are.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use tracing::Instrument;

use crate::tools;
use acacia_editor_client::EditorClient;
use acacia_editor_protocol::{
    agentic::Caller,
    routes::api::{EDITOR_SESSION_JOBS_CANCEL, EDITOR_SESSION_STATUS},
};

/// Longer than the 30 seconds `observe` may wait, so a full wait finishes
/// rather than timing out.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(35);

/// One MCP server over one targeted host.
///
/// Each call forks a connection of its own from the [`EditorClient`], so calls
/// in flight run side by side: a slow render or edit holds up nothing but
/// itself, and the editor answers queries while its session thread works. A
/// call waiting on the editor parks its task rather than a thread, leaving the
/// service loop free to answer pings and notifications.
///
/// Cloning shares that one client and the session identity it pinned. The HTTP
/// transport asks for a handler per session, and there is still only one host
/// behind them all.
#[derive(Clone)]
pub struct EditorMcpServer {
    proxy: Arc<EditorClient>,
    read_only: bool,
}

impl EditorMcpServer {
    pub fn new(mut proxy: EditorClient) -> Self {
        #[cfg(test)]
        crate::initialize_editor_registry();
        proxy.disconnect();
        Self {
            proxy: Arc::new(proxy),
            read_only: false,
        }
    }

    /// A server whose callers can only read. It says so with each run, and the
    /// session decides what counts as reading, since only it knows every tool.
    pub fn read_only(proxy: EditorClient) -> Self {
        Self {
            read_only: true,
            ..Self::new(proxy)
        }
    }
}

impl ServerHandler for EditorMcpServer {
    fn get_info(&self) -> ServerConfig {
        let access = if self.read_only {
            " This connection is read-only: the run tool accepts queries alone."
        } else {
            ""
        };
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE)
            .with_server_info(Implementation::new(
                "acacia-editor-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(format!("Search with the list tool, then ask it for the chosen operation with schema=true before calling the run tool. This connection stays with one editor session, windowed or headless. Edits share the unsaved state of the editor. Batches stop at the first error and keep earlier edits, unless atomic=true takes them all back. Pass expectRevision from {EDITOR_SESSION_STATUS} so that an edit based on an old read fails instead of landing on newer work. Carry the observe tool's cursors forward, re-query state after a gap, and observe every returned jobId until terminal to obtain its result. Run {EDITOR_SESSION_STATUS} to learn whether the session is ready for work. Request cancellation through {EDITOR_SESSION_JOBS_CANCEL}; disconnects do not cancel work. An abandoned job ignored cancellation and may still be running; an interrupted job's session ended first, so its edits are partial. Never replay an edit with an uncertain outcome automatically.{access}"))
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
        let started = Instant::now();
        let name = request.name.into_owned();
        let span = tracing::info_span!(
            target: "acacia::mcp",
            "mcp_call_tool",
            tool = %name,
        );
        async move {
            let mut arguments = Value::Object(request.arguments.unwrap_or_default());
            if matches!(name.as_str(), "list" | "run") {
                arguments["caller"] = json!(Caller::Agent);
            }
            if self.read_only && name == "run" {
                arguments["readOnly"] = json!(true);
            }
            let request = match tools::build_request(&name, &arguments) {
                Ok(request) => request,
                Err(error) => {
                    return Ok(CallToolResult::error(vec![ContentBlock::text(error.to_string())]).into());
                }
            };
            let operation = async {
                let mut proxy = self.proxy.fork();
                tools::call_tool(&mut proxy, &name, &request).await
            };
            // Poll cancellation and the deadline before the operation. Timeout's
            // inner-first polling could submit an expired edit when a connection
            // becomes ready together with the deadline.
            let result = tokio::select! {
                biased;
                _ = context.ct.cancelled() => return Ok(interrupted("cancelled")),
                _ = tokio::time::sleep(REQUEST_TIMEOUT) => return Ok(interrupted("timed out after 35 seconds")),
                result = operation => result,
            };
            tracing::info!(
                target: "acacia::mcp",
                tool = %name,
                elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
                is_error = result.is_error.unwrap_or(false),
                "mcp tool call completed"
            );
            Ok(result.into())
        }
        .instrument(span)
        .await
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
