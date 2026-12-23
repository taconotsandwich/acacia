use rmcp::service::ServerInitializeError;
use tokio::task::JoinError;

use crate::HttpTransportError;

/// Why a server could not start, or stopped other than by its client leaving.
#[derive(Debug, thiserror::Error)]
pub enum McpServerError {
    #[error("cannot start the async runtime: {0}")]
    BuildRuntime(#[source] std::io::Error),
    #[error("MCP initialize failed: {0}")]
    Initialize(#[source] Box<ServerInitializeError>),
    #[error("MCP service task failed: {0}")]
    ServiceTask(#[source] JoinError),
    #[error(transparent)]
    Http(#[from] HttpTransportError),
}
