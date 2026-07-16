use std::collections::HashSet;

use crate::core::error::NetError;
use crate::core::net::ConnectionId;
use crate::replication::acks::ConnectionAckState;
use crate::replication::wire::ReplicationMessage;

use super::server::PendingUpdate;

pub(super) struct SentBatch {
    pub(super) message: ReplicationMessage,
    pub(super) pending: Vec<PendingUpdate>,
    pub(super) deferred: Vec<PendingUpdate>,
}

#[cfg(test)]
pub(super) fn send_outbound_with(
    state: &mut ConnectionAckState,
    conn: ConnectionId,
    message: ReplicationMessage,
    pending: Vec<PendingUpdate>,
    send: impl FnMut(ConnectionId, &ReplicationMessage) -> Result<(), NetError>,
) -> Result<(), NetError> {
    let sent = send_message_with(state, conn, message, pending, send)?;
    if let Some(sent) = sent {
        commit_pending_updates(state, sent.message.tick, sent.pending);
        state.requeue_dirty(
            sent.deferred
                .iter()
                .map(|update| (update.entity, update.component)),
        );
    }
    Ok(())
}

pub(super) fn send_message_with(
    state: &mut ConnectionAckState,
    conn: ConnectionId,
    mut message: ReplicationMessage,
    mut pending: Vec<PendingUpdate>,
    mut send: impl FnMut(ConnectionId, &ReplicationMessage) -> Result<(), NetError>,
) -> Result<Option<SentBatch>, NetError> {
    let mut deferred_tail = Vec::new();
    debug_assert_eq!(message.entries.len(), pending.len());
    debug_assert!(
        pending
            .iter()
            .filter(|update| !update.replace_existing)
            .count()
            <= state.available_pending_slots()
    );
    loop {
        match send(conn, &message) {
            Ok(()) => break,
            Err(NetError::FrameTooLarge(_)) if message.entries.len() > 1 => {
                let retained = message.entries.len().div_ceil(2);
                let _tail_entries = message.entries.split_off(retained);
                let retained_entities: HashSet<_> =
                    message.entries.iter().map(|entry| entry.entity).collect();
                message
                    .spawns
                    .retain(|network_id| retained_entities.contains(network_id));
                let mut tail_pending = pending.split_off(retained);
                tail_pending.append(&mut deferred_tail);
                deferred_tail = tail_pending;
            }
            Err(NetError::FrameTooLarge(size)) => {
                if let Some(update) = pending.first() {
                    let key = (update.entity, update.component);
                    state.mark_oversized(key);
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "quarantined replication value {key:?} after {size}-byte frame rejection"
                    );
                }
                state.requeue_dirty(
                    deferred_tail
                        .iter()
                        .map(|update| (update.entity, update.component)),
                );
                return Ok(None);
            }
            Err(error) => {
                state.requeue_dirty(
                    pending
                        .iter()
                        .chain(deferred_tail.iter())
                        .map(|update| (update.entity, update.component)),
                );
                return Err(error);
            }
        }
    }
    Ok(Some(SentBatch {
        message,
        pending,
        deferred: deferred_tail,
    }))
}

pub(super) fn commit_pending_updates(
    state: &mut ConnectionAckState,
    tick: u32,
    pending: Vec<PendingUpdate>,
) {
    let heartbeat_due_tick = pending
        .iter()
        .any(|update| update.schedule_heartbeat)
        .then_some(tick);
    state.record_sent_message(heartbeat_due_tick);
    for update in pending {
        state.mark_sent((update.entity, update.component));
        let inserted = if update.replace_existing {
            state.replace_pending(update.entity, update.component, tick, update.bytes)
        } else {
            state.insert_pending(update.entity, update.component, tick, update.bytes)
        };
        debug_assert!(inserted);
    }
}
