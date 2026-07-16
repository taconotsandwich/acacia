use acacia_core::Resource;

use crate::core::net::ConnectionId;

/// Client-side tracker: the highest tick observed in an incoming
/// `ReplicationMessage`, and the highest tick already acked back to the
/// server. The client sends one `ReplicationAck` per frame whenever the
/// received cursor exceeds the acked cursor.
#[derive(Default)]
pub struct ClientAckCursor {
    pub last_received_tick: u32,
    pub last_acked_tick: u32,
    /// Connection the next ack should target. For W4 we only support a
    /// single upstream server connection per client, so the latest sender
    /// wins.
    pub pending_ack_to: Option<ConnectionId>,
}

impl ClientAckCursor {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

impl Resource for ClientAckCursor {}
