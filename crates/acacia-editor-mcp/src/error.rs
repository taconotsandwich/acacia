use std::fmt;

use acacia_editor_client::EditorClientError;
use rmcp::service::ServerInitializeError;
use tokio::task::JoinError;

use crate::HttpTransportError;

/// Why a server could not start, or stopped other than by its client leaving.
#[derive(Debug)]
pub enum McpServerError {
    BuildRuntime(std::io::Error),
    ResolveTarget(EditorClientError),
    Initialize(Box<ServerInitializeError>),
    ServiceTask(JoinError),
    Http(HttpTransportError),
}

impl From<HttpTransportError> for McpServerError {
    fn from(error: HttpTransportError) -> Self {
        Self::Http(error)
    }
}

impl fmt::Display for McpServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuildRuntime(source) => write!(f, "cannot start the async runtime: {source}"),
            Self::ResolveTarget(error) => error.fmt(f),
            Self::Initialize(source) => write!(f, "MCP initialize failed: {source}"),
            Self::ServiceTask(source) => write!(f, "MCP service task failed: {source}"),
            Self::Http(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for McpServerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BuildRuntime(source) => Some(source),
            Self::ResolveTarget(error) => error.source(),
            Self::Initialize(source) => Some(source),
            Self::ServiceTask(source) => Some(source),
            Self::Http(error) => error.source(),
        }
    }
}
