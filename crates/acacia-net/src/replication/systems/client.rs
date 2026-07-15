use std::cmp::Ordering;
use std::collections::HashMap;

use acacia_ecs::World;

use crate::core::sender::Sender;
use crate::replication::acks::{cmp_tick, ClientAckCursor, ReplicationAcks};
use crate::replication::registry::ReplicationRegistry;
use crate::replication::wire::{ReplicationAck, ReplicationMessage};
use crate::NetInbox;

/// Inverse of `entity_bits`.
fn entity_from_bits(raw: u64) -> acacia_core::Entity {
    let index = raw as u32;
    let generation = (raw >> 32) as u32;
    acacia_core::Entity::new(index, generation)
}

pub(super) fn tick_is_newer(candidate: u32, current: u32) -> bool {
    candidate != 0 && (current == 0 || matches!(cmp_tick(candidate, current), Ordering::Greater))
}

pub(super) fn tick_is_newest(candidate: u32, current: Option<u32>) -> bool {
    current.is_none_or(|current| matches!(cmp_tick(candidate, current), Ordering::Greater))
}

// ---------------------------------------------------------------------------
// Client-side: NetApply + ack outbound
// ---------------------------------------------------------------------------

/// Apply received `ReplicationMessage`s on the client, advancing the
/// "highest received tick" counter and queuing an outbound ack.
///
/// W6 INTEGRATION NOTE (NetInbox<ReplicationMessage> dual-consumer):
/// This is the **canonical drainer** of `NetInbox<ReplicationMessage>`
/// when `ReplicationPlugin::client` is installed. After applying each
/// message, we re-publish it into [`ReplicationApplied`] so other
/// subscribers (interpolation, prediction bridge) can observe the
/// applied stream without re-draining the inbox. See
/// `replication/applied.rs` for the design rationale (Option (b) from
/// the W4.5 integration prompt).
pub(crate) fn net_apply_client(world: &mut World) {
    if world.get_resource::<ReplicationRegistry>().is_none() {
        return;
    }
    if world
        .get_resource::<NetInbox<ReplicationMessage>>()
        .is_none()
    {
        return;
    }

    // Drain inbox first so we release the borrow before calling per-entry
    // mutators on `world`.
    let messages = world.resource::<NetInbox<ReplicationMessage>>().drain();

    if messages.is_empty() {
        return;
    }

    // W6 INTEGRATION NOTE: stash a clone of each message into the fan-out
    // resource (`ReplicationApplied`) **before** applying. We push before
    // apply so downstream consumers see the same set of messages even if
    // an apply mid-batch fails for a type — they make their own decisions
    // about what to ingest.
    if world
        .get_resource::<crate::replication::applied::ReplicationApplied>()
        .is_some()
    {
        let applied = world.resource_mut::<crate::replication::applied::ReplicationApplied>();
        for inc in &messages {
            applied.push(crate::replication::applied::AppliedMessage {
                from: inc.from,
                channel: inc.channel,
                message: inc.message.clone(),
            });
        }
    }

    // Snapshot the (wire_id -> apply fns) so we don't hold a borrow on the
    // registry while we mutate `world`.
    let apply_table: HashMap<
        crate::replication::wire::ReplicatedTypeId,
        (
            crate::replication::registry::ApplyFullFn,
            crate::replication::registry::ApplyDeltaFn,
            &'static str,
        ),
    > = {
        let reg = world.resource::<ReplicationRegistry>();
        let mut t = HashMap::new();
        for rec in reg.iter() {
            t.insert(
                rec.wire_id,
                (
                    rec.apply_full.clone(),
                    rec.apply_delta.clone(),
                    rec.type_name,
                ),
            );
        }
        t
    };

    let mut highest_tick = None;
    let mut origin = None;

    for inc in messages {
        if tick_is_newest(inc.message.tick, highest_tick) {
            highest_tick = Some(inc.message.tick);
            origin = Some(inc.from);
        }
        for entry in inc.message.entries {
            let wire_id = crate::replication::wire::ReplicatedTypeId(entry.type_id);
            let entity = entity_from_bits(entry.entity);
            let (apply_full, apply_delta, name) = match apply_table.get(&wire_id) {
                Some(v) => v.clone(),
                None => {
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "received entry for unknown wire id 0x{:016x}; dropping",
                        wire_id.raw()
                    );
                    continue;
                }
            };
            let result = if entry.full {
                apply_full(world, entity, &entry.payload)
            } else {
                apply_delta(world, entity, &entry.payload)
            };
            if let Err(e) = result {
                tracing::warn!(
                    target: "acacia_net::replication",
                    "apply {} for {:?}: {}",
                    name,
                    entity,
                    e
                );
            }
        }
    }

    // Track highest tick for ack send.
    if let Some(highest_tick) = highest_tick {
        if let Some(state) = world.get_resource_mut::<crate::replication::acks::ClientAckCursor>() {
            if tick_is_newer(highest_tick, state.last_received_tick) {
                state.last_received_tick = highest_tick;
                state.pending_ack_to = origin;
            }
        }
    }
}

/// Client-side ack sender. Emits one `ReplicationAck` per tick to the
/// connection that fed us the latest snapshot.
pub(crate) fn net_send_acks(world: &mut World) {
    let sender = match world.get_resource::<Sender<ReplicationAck>>() {
        Some(s) => s.clone(),
        None => return,
    };
    let state = match world.get_resource_mut::<ClientAckCursor>() {
        Some(state) => state,
        None => return,
    };
    if let Err(e) = send_pending_ack_with(state, |conn, ack| sender.send(conn, ack)) {
        tracing::warn!(
            target: "acacia_net::replication",
            "ack send failed: {e}"
        );
    }
}

pub(super) fn send_pending_ack_with<E>(
    state: &mut ClientAckCursor,
    send: impl FnOnce(crate::core::net::ConnectionId, ReplicationAck) -> Result<(), E>,
) -> Result<bool, E> {
    if state.last_received_tick == state.last_acked_tick {
        return Ok(false);
    }
    let Some(conn) = state.pending_ack_to else {
        return Ok(false);
    };
    let tick = state.last_received_tick;
    send(conn, ReplicationAck { tick })?;
    state.last_acked_tick = tick;
    Ok(true)
}

/// Server-side: drain incoming acks, advance per-connection baseline.
pub(crate) fn net_recv_acks(world: &mut World) {
    if world.get_resource::<NetInbox<ReplicationAck>>().is_none() {
        return;
    }
    let incoming = world.resource::<NetInbox<ReplicationAck>>().drain();
    if incoming.is_empty() {
        return;
    }
    let acks = match world.get_resource_mut::<ReplicationAcks>() {
        Some(a) => a,
        None => return,
    };
    for inc in incoming {
        let state = acks.ensure(inc.from);
        state.advance_ack(inc.message.tick);
    }
}

/// Server-side: drop `ReplicationAcks` entries for connections that have
/// disconnected since the last frame.
///
/// Without this, `ConnectionAckState::baselines` and `::pending` would grow
/// indefinitely with entries for dead clients — see the W4.5
/// correctness/integration review (B2).
pub fn net_recv_disconnect(world: &mut World) {
    let to_remove: Vec<crate::core::net::ConnectionId> =
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events
                .iter()
                .filter_map(|ev| match ev {
                    crate::core::net::NetEvent::Disconnected { conn, .. } => Some(*conn),
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        };
    if to_remove.is_empty() {
        return;
    }
    if let Some(acks) = world.get_resource_mut::<ReplicationAcks>() {
        for conn in to_remove {
            acks.remove(conn);
        }
    }
}
