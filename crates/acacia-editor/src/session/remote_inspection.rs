//! Shared remote inspection endpoint and transport connection owned by [`EditorSession`].
//!
//! Profiler, Audio Monitor, Behavior, Animation, and the UI Live Debugger all
//! inspect remote runtime players through this single session-owned connection
//! instead of maintaining separate per-panel sockets or endpoint state.

use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};

use super::EditorSession;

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
// WAVE-MERGE(lane-2): wire default connector using `acacia_inspection::RemoteInspectionClient::connect(endpoint)`
// once Lane 2 lands `RemoteInspectionClient` in `crates/acacia-inspection`.
pub type RemoteInspectionConnector = fn(&str) -> Result<Box<dyn InspectionTransport + Send>, String>;

/// Shared connection state and active [`InspectionTransport`] for remote runtimes.
#[derive(Default)]
pub struct RemoteInspectionSession {
    endpoint: Option<String>,
    status: RemoteInspectionStatus,
    transport: Option<Box<dyn InspectionTransport + Send>>,
    connector: Option<RemoteInspectionConnector>,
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

    pub fn connect(&mut self, endpoint: &str) -> Result<(), String> {
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            return Err("Remote inspection endpoint cannot be empty.".to_owned());
        }
        self.endpoint = Some(trimmed.to_owned());
        let Some(connector) = self.connector else {
            // WAVE-MERGE(lane-2): invoke `acacia_inspection::RemoteInspectionClient::connect(trimmed)` here.
            let message = format!("Remote inspection transport is not linked yet for '{trimmed}'.");
            self.status = RemoteInspectionStatus::Error(message.clone());
            self.transport = None;
            return Err(message);
        };
        self.status = RemoteInspectionStatus::Connecting;
        match connector(trimmed) {
            Ok(transport) => {
                self.transport = Some(transport);
                self.status = RemoteInspectionStatus::Connected;
                Ok(())
            }
            Err(error) => {
                self.transport = None;
                self.status = RemoteInspectionStatus::Error(error.clone());
                Err(error)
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

    pub fn set_remote_inspection_connector(&mut self, connector: Option<RemoteInspectionConnector>) {
        self.remote_inspection.set_connector(connector);
    }

    pub fn connect_remote_inspection(&mut self, endpoint: &str) -> Result<(), String> {
        let result = self.remote_inspection.connect(endpoint);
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
}
