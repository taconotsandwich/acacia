//! Domain provider trait and shared identity/playback-history helpers.

use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistory};
use acacia_ecs::World;
use uuid::Uuid;

use crate::{GraphRevision, InspectionIdentity, InspectionRecord};

/// Construct an [`InspectionIdentity`] for an entity and optional graph revision.
pub fn identity(entity: Uuid, graph_revision: Option<GraphRevision>) -> InspectionIdentity {
    InspectionIdentity {
        entity,
        graph_revision,
        execution: None,
        source_node: None,
    }
}

/// Encode one domain-level summary [`InspectionRecord`] under [`Uuid::nil()`].
pub fn summary_record(payload: Vec<u8>) -> InspectionRecord {
    InspectionRecord {
        identity: identity(Uuid::nil(), None),
        payload,
    }
}

/// Error returned by an [`InspectionProvider`] while answering a capture or command request.
#[derive(Debug, thiserror::Error)]
pub enum InspectionProviderError {
    #[error("the {domain} domain takes no commands")]
    CommandsUnsupported { domain: String },
    #[error(transparent)]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("invalid inspection query: {0}")]
    InvalidQuery(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("invalid inspection command: {0}")]
    InvalidCommand(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("missing runtime state: {0}")]
    MissingState(String),
    #[error("{0}")]
    Failed(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Encode a shared [`PlaybackHistory`] summary record under [`Uuid::nil()`].
pub fn history_record(history: &PlaybackHistory) -> Result<InspectionRecord, acacia_binary::BinaryError> {
    Ok(summary_record(typed_payload::encode(
        PLAYBACK_HISTORY_PAYLOAD,
        &history.entries(),
    )?))
}

/// One domain's way of reading and commanding a running world for an inspector.
///
/// Capturing reads and does not write: looking at a game must not change it. A
/// domain whose panel can also change the game handles that separately in
/// [`command`](Self::command).
pub trait InspectionProvider: Send {
    /// The name a request asks this domain by.
    fn domain(&self) -> &str;

    /// Set up what `capture` will read, in a session about to start.
    fn prepare(&self, app: &mut App) {
        let _ = app;
    }

    /// Capture what `query` asks of `world`. The query and the payloads of the
    /// records are in the domain's own format, for its reader alone to decode.
    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError>;

    /// Do what `command` asks of `world`, in the domain's own format, and report
    /// what it changed. A domain takes no commands unless it says otherwise.
    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let _ = (world, command);
        Err(InspectionProviderError::CommandsUnsupported {
            domain: self.domain().to_owned(),
        })
    }
}
