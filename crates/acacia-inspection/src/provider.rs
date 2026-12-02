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

/// Encode a shared [`PlaybackHistory`] summary record under [`Uuid::nil()`].
pub fn history_record(history: &PlaybackHistory) -> Result<InspectionRecord, String> {
    Ok(summary_record(
        typed_payload::encode(PLAYBACK_HISTORY_PAYLOAD, &history.entries()).map_err(|error| error.to_string())?,
    ))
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
    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String>;

    /// Do what `command` asks of `world`, in the domain's own format, and report
    /// what it changed. A domain takes no commands unless it says otherwise.
    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let _ = (world, command);
        Err(format!("the {} domain takes no commands", self.domain()))
    }
}
