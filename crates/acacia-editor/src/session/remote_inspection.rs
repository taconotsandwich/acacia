//! Shared remote inspection endpoint and transport connection owned by [`EditorSession`].
//!
//! Profiler, Audio Monitor, Behavior, Animation, and the UI Live Debugger all
//! inspect remote runtime players through this single session-owned connection
//! instead of maintaining separate per-panel sockets or endpoint state.

use std::cell::RefCell;
use std::task::Waker;

use acacia_inspection::{
    ENDPOINT_LOG_PREFIX, InspectToken, InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable,
    PlaySessionId, RemoteEndpoint, RemoteInspectionClient, RemoteWireError,
};
use acacia_profiler::ProfilerTarget;

use super::EditorSession;

/// Failure parsing or connecting to a remote runtime inspection endpoint.
#[derive(Debug, thiserror::Error)]
pub enum RemoteInspectionError {
    #[error("Remote inspection endpoint cannot be empty.")]
    EmptyEndpoint,
    #[error("Remote inspection connection requires '<endpoint> <64-hex-token>' or calling connect_with_token.")]
    MissingToken,
    #[error("Remote inspection endpoint contains unexpected trailing tokens.")]
    TrailingTokens,
    #[error("Invalid remote inspection endpoint '{endpoint}': {source}")]
    InvalidEndpoint {
        endpoint: String,
        #[source]
        source: RemoteWireError,
    },
    #[error("Invalid remote inspection token: {0}")]
    InvalidToken(#[source] RemoteWireError),
    #[error("{0}")]
    Connect(#[from] InspectionUnavailable),
}

/// Connection lifecycle for the active remote runtime inspection target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RemoteInspectionStatus {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

impl RemoteInspectionStatus {
    pub fn label(&self) -> &str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Error(message) => message.as_str(),
        }
    }
}

/// Connector callback used to open an [`InspectionTransport`] to a remote player endpoint.
pub type RemoteInspectionConnector = fn(&str) -> Result<Box<dyn InspectionTransport + Send>, RemoteInspectionError>;

/// Shared connection state and active [`InspectionTransport`] for remote runtimes.
#[derive(Default)]
pub struct RemoteInspectionSession {
    endpoint: Option<String>,
    status: RemoteInspectionStatus,
    transport: Option<Box<dyn InspectionTransport + Send>>,
    connector: Option<RemoteInspectionConnector>,
    waker: RefCell<Option<Waker>>,
}

impl std::fmt::Debug for RemoteInspectionSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteInspectionSession")
            .field("endpoint", &self.endpoint)
            .field("status", &self.status)
            .field("connected", &self.is_connected())
            .finish()
    }
}

impl RemoteInspectionSession {
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    pub fn status(&self) -> &RemoteInspectionStatus {
        &self.status
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.status, RemoteInspectionStatus::Connected) && self.transport.is_some()
    }

    pub fn session(&self) -> Option<PlaySessionId> {
        self.transport.as_ref()?.session()
    }

    pub fn set_connector(&mut self, connector: Option<RemoteInspectionConnector>) {
        self.connector = connector;
    }

    pub fn set_waker(&self, waker: Waker) {
        if let Some(transport) = self.transport.as_ref() {
            transport.set_waker(waker.clone());
        }
        *self.waker.borrow_mut() = Some(waker);
    }

    pub fn connect(&mut self, endpoint: &str) -> Result<(), RemoteInspectionError> {
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            return Err(RemoteInspectionError::EmptyEndpoint);
        }
        if let Some(connector) = self.connector {
            self.endpoint = Some(trimmed.to_owned());
            self.status = RemoteInspectionStatus::Connecting;
            return match connector(trimmed) {
                Ok(transport) => {
                    if let Some(waker) = self.waker.borrow().as_ref().cloned() {
                        transport.set_waker(waker);
                    }
                    self.transport = Some(transport);
                    self.status = RemoteInspectionStatus::Connected;
                    Ok(())
                }
                Err(error) => {
                    self.transport = None;
                    self.status = RemoteInspectionStatus::Error(error.to_string());
                    Err(error)
                }
            };
        }
        let (addr, token) = parse_endpoint_and_token(trimmed)?;
        self.connect_client(addr, token)
    }

    pub fn connect_with_token(&mut self, endpoint: &str, token: &str) -> Result<(), RemoteInspectionError> {
        let trimmed_endpoint = endpoint.trim();
        if trimmed_endpoint.is_empty() {
            return Err(RemoteInspectionError::EmptyEndpoint);
        }
        let parsed_endpoint =
            RemoteEndpoint::parse(trimmed_endpoint).map_err(|source| RemoteInspectionError::InvalidEndpoint {
                endpoint: trimmed_endpoint.to_owned(),
                source,
            })?;
        let parsed_token = InspectToken::from_hex(token.trim()).map_err(RemoteInspectionError::InvalidToken)?;
        self.connect_client(parsed_endpoint, parsed_token)
    }

    fn connect_client(&mut self, endpoint: RemoteEndpoint, token: InspectToken) -> Result<(), RemoteInspectionError> {
        self.endpoint = Some(endpoint.to_string());
        self.status = RemoteInspectionStatus::Connecting;
        let client = RemoteInspectionClient::connect(endpoint, token);
        let timeout = client.options().connect_timeout;
        match client.wait_connected(timeout) {
            Ok(_) => {
                if let Some(waker) = self.waker.borrow().as_ref().cloned() {
                    client.set_waker(waker);
                }
                self.transport = Some(Box::new(client));
                self.status = RemoteInspectionStatus::Connected;
                Ok(())
            }
            Err(error) => {
                self.transport = None;
                self.status = RemoteInspectionStatus::Error(error.to_string());
                Err(RemoteInspectionError::Connect(error))
            }
        }
    }

    pub fn connect_with_transport(
        &mut self,
        endpoint: impl Into<String>,
        transport: Box<dyn InspectionTransport + Send>,
    ) {
        let endpoint = endpoint.into();
        let trimmed = endpoint.trim();
        self.endpoint = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        if let Some(waker) = self.waker.borrow().as_ref().cloned() {
            transport.set_waker(waker);
        }
        self.transport = Some(transport);
        self.status = RemoteInspectionStatus::Connected;
    }

    pub fn disconnect(&mut self) {
        self.transport = None;
        self.status = RemoteInspectionStatus::Disconnected;
    }

    pub fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let Some(transport) = self.transport.as_mut() else {
            return Err(InspectionUnavailable::NoSession);
        };
        let requested = request.session;
        transport.capture(request)?.scoped_to(requested)
    }

    pub fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let Some(transport) = self.transport.as_mut() else {
            return Err(InspectionUnavailable::NoSession);
        };
        let requested = request.session;
        transport.command(request)?.scoped_to(requested)
    }
}

fn parse_endpoint_and_token(spec: &str) -> Result<(RemoteEndpoint, InspectToken), RemoteInspectionError> {
    let body = spec
        .trim()
        .strip_prefix(ENDPOINT_LOG_PREFIX)
        .map_or(spec.trim(), str::trim_start);
    let mut parts = body.split_whitespace();
    let Some(endpoint_raw) = parts.next() else {
        return Err(RemoteInspectionError::EmptyEndpoint);
    };
    let Some(token_raw) = parts.next() else {
        return Err(RemoteInspectionError::MissingToken);
    };
    if parts.next().is_some() {
        return Err(RemoteInspectionError::TrailingTokens);
    }
    let endpoint = RemoteEndpoint::parse(endpoint_raw).map_err(|source| RemoteInspectionError::InvalidEndpoint {
        endpoint: endpoint_raw.to_owned(),
        source,
    })?;
    let token = InspectToken::from_hex(token_raw).map_err(RemoteInspectionError::InvalidToken)?;
    Ok((endpoint, token))
}

impl EditorSession {
    /// Configured remote inspection endpoint (`host:port`), if any.
    pub fn remote_inspection_endpoint(&self) -> Option<&str> {
        self.remote_inspection.endpoint()
    }

    /// Connection status for the shared remote inspection target.
    pub fn remote_inspection_status(&self) -> &RemoteInspectionStatus {
        self.remote_inspection.status()
    }

    /// True while a remote inspection transport is connected.
    pub fn is_remote_inspection_connected(&self) -> bool {
        self.remote_inspection.is_connected()
    }

    /// Active remote session token to tag remote inspection requests with.
    pub fn remote_inspection_session(&self) -> Option<PlaySessionId> {
        self.remote_inspection.session()
    }

    /// Session identifier for the currently active inspection source (local Play
    /// or shared Remote connection, honoring an explicit `ProfilerTarget::Remote`).
    pub fn active_inspection_session(&self) -> Option<PlaySessionId> {
        if self.profiler_target() == ProfilerTarget::Remote {
            return self.remote_inspection_session();
        }
        self.play_inspection_session()
            .or_else(|| self.remote_inspection_session())
    }

    /// The active inspection session as snapshots show it: the one that was
    /// active at the last [`Self::publish_snapshot`] or
    /// [`Self::follow_inspection_session`]. A connection opens and drops on a
    /// thread of its own, so two snapshots that each asked for the session
    /// could differ with nothing to say why.
    pub fn shown_inspection_session(&self) -> Option<PlaySessionId> {
        self.shown_inspection_session.get()
    }

    /// Show the session that is active now, and say whether that is another
    /// one than snapshots showed.
    pub fn follow_inspection_session(&self) -> bool {
        let active = self.active_inspection_session();
        self.shown_inspection_session.replace(active) != active
    }

    pub fn set_remote_inspection_connector(&mut self, connector: Option<RemoteInspectionConnector>) {
        self.remote_inspection.set_connector(connector);
    }

    /// Wake `waker` when a connected remote inspection transport changes its
    /// session on a thread of its own.
    pub fn set_waker(&self, waker: Waker) {
        self.remote_inspection.set_waker(waker);
    }

    pub fn connect_remote_inspection(&mut self, endpoint: &str) -> Result<(), RemoteInspectionError> {
        let result = self.remote_inspection.connect(endpoint);
        self.publish_snapshot();
        result
    }

    pub fn connect_remote_inspection_with_token(
        &mut self,
        endpoint: &str,
        token: &str,
    ) -> Result<(), RemoteInspectionError> {
        let result = self.remote_inspection.connect_with_token(endpoint, token);
        self.publish_snapshot();
        result
    }

    pub fn connect_remote_inspection_transport(
        &mut self,
        endpoint: impl Into<String>,
        transport: impl InspectionTransport + Send + 'static,
    ) {
        self.remote_inspection
            .connect_with_transport(endpoint, Box::new(transport));
        self.publish_snapshot();
    }

    pub fn disconnect_remote_inspection(&mut self) {
        self.remote_inspection.disconnect();
        self.publish_snapshot();
    }

    /// Ask the connected remote runtime for a domain snapshot.
    pub fn inspect_remote(&mut self, request: InspectionRequest) -> InspectionReply {
        self.remote_inspection.capture(request)
    }

    /// Hand a domain of the connected remote runtime a command.
    pub fn command_remote(&mut self, request: InspectionRequest) -> InspectionReply {
        self.remote_inspection.command(request)
    }

    /// Ask the active Play or Remote inspection source for a domain snapshot.
    pub fn inspect_active(&mut self, request: InspectionRequest) -> InspectionReply {
        let use_remote = self.profiler_target() == ProfilerTarget::Remote
            || (self.remote_inspection_session() == Some(request.session)
                && self.play_inspection_session() != Some(request.session))
            || self.play_inspection_session().is_none();
        if use_remote && self.remote_inspection.is_connected() {
            self.remote_inspection.capture(request)
        } else {
            self.inspect_play(request)
        }
    }

    /// Hand the active Play or Remote inspection source a domain command.
    pub fn command_active(&mut self, request: InspectionRequest) -> InspectionReply {
        let use_remote = self.profiler_target() == ProfilerTarget::Remote
            || (self.remote_inspection_session() == Some(request.session)
                && self.play_inspection_session() != Some(request.session))
            || self.play_inspection_session().is_none();
        if use_remote && self.remote_inspection.is_connected() {
            self.remote_inspection.command(request)
        } else {
            self.command_play(request)
        }
    }
}
