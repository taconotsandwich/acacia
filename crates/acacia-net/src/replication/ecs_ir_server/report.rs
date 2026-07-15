use crate::core::net::ConnectionId;

use super::super::bridge::ReplicationBridgeError;
use super::errors::EcsIrServerError;

pub(super) struct PeerEmission {
    pub(super) chunks: usize,
    pub(super) bytes: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct EcsIrServerPeerFailure {
    pub(super) peer: ConnectionId,
    pub(super) error: EcsIrServerError,
}

impl EcsIrServerPeerFailure {
    pub const fn peer(&self) -> ConnectionId {
        self.peer
    }

    pub const fn error(&self) -> &EcsIrServerError {
        &self.error
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct EcsIrServerEmission {
    pub(super) ready_peers: Vec<ConnectionId>,
    pub(super) retained_chunks: usize,
    pub(super) retained_bytes: usize,
    pub(super) journal_covered: bool,
    pub(super) blocked_peers: Vec<ConnectionId>,
    pub(super) terminal_failures: Vec<EcsIrServerPeerFailure>,
    pub(super) global_backpressure: Option<ReplicationBridgeError>,
}

impl EcsIrServerEmission {
    pub(super) fn empty() -> Self {
        Self {
            ready_peers: Vec::new(),
            retained_chunks: 0,
            retained_bytes: 0,
            journal_covered: false,
            blocked_peers: Vec::new(),
            terminal_failures: Vec::new(),
            global_backpressure: None,
        }
    }

    pub(super) fn reconciled_empty() -> Self {
        Self {
            journal_covered: true,
            ..Self::empty()
        }
    }

    pub fn ready_peers(&self) -> &[ConnectionId] {
        &self.ready_peers
    }

    pub const fn retained_chunks(&self) -> usize {
        self.retained_chunks
    }

    pub const fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    pub const fn journal_covered(&self) -> bool {
        self.journal_covered
    }

    pub fn blocked_peers(&self) -> &[ConnectionId] {
        &self.blocked_peers
    }

    pub fn terminal_failures(&self) -> &[EcsIrServerPeerFailure] {
        &self.terminal_failures
    }

    pub const fn global_backpressure(&self) -> Option<&ReplicationBridgeError> {
        self.global_backpressure.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn backpressured_failure_for_test(
        ready_peers: Vec<ConnectionId>,
        peer: ConnectionId,
        error: EcsIrServerError,
        global_backpressure: ReplicationBridgeError,
    ) -> Self {
        Self {
            ready_peers,
            retained_chunks: 0,
            retained_bytes: 0,
            journal_covered: false,
            blocked_peers: Vec::new(),
            terminal_failures: vec![EcsIrServerPeerFailure { peer, error }],
            global_backpressure: Some(global_backpressure),
        }
    }
}

pub(super) fn rotate_ready_peers(
    peers: &[ConnectionId],
    cursor: Option<ConnectionId>,
) -> Vec<ConnectionId> {
    let split = cursor.map_or(0, |cursor| peers.partition_point(|peer| peer.0 <= cursor.0));
    peers[split..]
        .iter()
        .chain(&peers[..split])
        .copied()
        .collect()
}

pub(super) fn projected_replacement_count(
    total: usize,
    replaced: usize,
    replacement: usize,
) -> Result<usize, EcsIrServerError> {
    total
        .checked_sub(replaced)
        .and_then(|count| count.checked_add(replacement))
        .ok_or(EcsIrServerError::CounterOverflow)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum PeerEmissionErrorDisposition {
    Resumable,
    Terminal,
    Global,
}

pub(super) fn peer_emission_error_disposition(
    error: &EcsIrServerError,
) -> PeerEmissionErrorDisposition {
    match error {
        EcsIrServerError::PeerBridge {
            source:
                ReplicationBridgeError::PeerQueueCapacity | ReplicationBridgeError::PeerByteCapacity,
            ..
        } => PeerEmissionErrorDisposition::Resumable,
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity,
            ..
        } => PeerEmissionErrorDisposition::Global,
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::UnknownPeer | ReplicationBridgeError::DisconnectPending,
            ..
        }
        | EcsIrServerError::PeerEntityBaselineLimit
        | EcsIrServerError::PeerScriptBaselineLimit
        | EcsIrServerError::AggregatePeerEntityBaselineLimit { .. }
        | EcsIrServerError::AggregatePeerScriptBaselineLimit { .. }
        | EcsIrServerError::SequenceExhausted => PeerEmissionErrorDisposition::Terminal,
        _ => PeerEmissionErrorDisposition::Global,
    }
}

pub(super) fn global_bridge_backpressure(
    error: &EcsIrServerError,
) -> Option<ReplicationBridgeError> {
    match error {
        EcsIrServerError::PeerBridge {
            source: ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity,
            ..
        } => {
            let EcsIrServerError::PeerBridge { source, .. } = error else {
                unreachable!()
            };
            Some(source.clone())
        }
        _ => None,
    }
}
