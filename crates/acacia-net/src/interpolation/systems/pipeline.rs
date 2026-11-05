use acacia_ecs::World;

use crate::NetInbox;
use crate::core::net::{ConnectionId, NetEvent, NetworkSession};
use crate::interpolation::config::{InterpolationConfig, RenderClock};
use crate::interpolation::registry::InterpolationRegistry;
use crate::replication::InboundEntityDomain;
use crate::replication::wire::{ReplicatedTypeId, ReplicationMessage};

use super::standalone::{apply_standalone_structures, forget_interpolated_entity};

// ---------------------------------------------------------------------------
// Ingest: drain the inbox into per-type snapshot buffers.
// ---------------------------------------------------------------------------

/// Drain `Res<NetInbox<ReplicationMessage>>`, advance the
/// [`RenderClock`], and push every registered snapshot into its
/// per-type [`SnapshotBuffer<T>`](crate::interpolation::SnapshotBuffer).
/// Full snapshots are decoded from the payload; deltas are read from
/// the current ECS component after replication has applied them.
pub fn net_interp_ingest(world: &mut World) {
    if world.get_resource::<InterpolationRegistry>().is_none() {
        return;
    }

    // W6 INTEGRATION NOTE: prefer the `ReplicationApplied` fan-out when
    // `ReplicationPlugin::client` is installed (it published this
    // resource in `Update` before us). Fall back to draining
    // `NetInbox<ReplicationMessage>` directly when there is no
    // replication client (standalone interpolation). This is the
    // dual-consumer resolution shipped by W6 — see
    // `replication/applied.rs` for the design rationale.

    enum Source {
        FanOut(Vec<crate::replication::applied::AppliedMessage>),
        Inbox(Vec<crate::core::message::NetIncoming<ReplicationMessage>>),
    }

    let source: Source =
        match world.get_resource::<crate::replication::applied::ReplicationApplied>() {
            Some(applied) => {
                // Clone-not-drain: other consumers (prediction bridge,
                // debug overlays) may read the same fan-out this frame. The
                // `clear_replication_applied` system clears it in
                // `LateUpdate`.
                let cloned: Vec<crate::replication::applied::AppliedMessage> =
                    applied.iter().cloned().collect();
                if cloned.is_empty() {
                    return;
                }
                Source::FanOut(cloned)
            }
            _ => {
                if world
                    .get_resource::<NetInbox<ReplicationMessage>>()
                    .is_some()
                {
                    let drained = world.resource::<NetInbox<ReplicationMessage>>().drain();
                    if drained.is_empty() {
                        return;
                    }
                    Source::Inbox(drained)
                } else {
                    return;
                }
            }
        };

    // Snapshot the registry's per-type ingest closures so we can
    // release the `&` borrow on the registry before invoking them on
    // `&mut World`.
    let ingest_table: std::collections::HashMap<
        ReplicatedTypeId,
        (
            crate::interpolation::registry::IngestFullFn,
            crate::interpolation::registry::IngestCurrentFn,
            crate::interpolation::registry::ForgetEntityFn,
        ),
    > = {
        let reg = world.resource::<InterpolationRegistry>();
        reg.iter()
            .map(|rec| {
                (
                    rec.wire_id,
                    (
                        rec.ingest_full.clone(),
                        rec.ingest_current.clone(),
                        rec.forget_snapshot.clone(),
                    ),
                )
            })
            .collect()
    };

    // Helper to ingest one message regardless of source.
    let ingest_one = |world: &mut World,
                      peer: ConnectionId,
                      tick: u32,
                      entries: &[crate::replication::wire::DeltaEntry]| {
        for entry in entries {
            let wire_id = ReplicatedTypeId(entry.type_id);
            let Some((ingest_full, ingest_current, _)) = ingest_table.get(&wire_id) else {
                continue;
            };
            let Some(entity) = world
                .resource::<crate::replication::entity::NetworkEntityMappings>()
                .resolve(peer, entry.entity)
            else {
                tracing::warn!(
                    target: "acacia_net::interpolation",
                    "dropping interpolation entry for unmapped network entity {:?}",
                    entry.entity
                );
                continue;
            };
            let result = if entry.full {
                ingest_full(world, entity, tick, &entry.payload)
            } else {
                ingest_current(world, entity, tick)
            };
            if let Err(e) = result {
                tracing::warn!(
                    target: "acacia_net::interpolation",
                    "ingest for {:?} (entity={:?}, tick={}): {}",
                    wire_id, entity, tick, e
                );
            }
        }
    };

    match source {
        Source::FanOut(msgs) => {
            for m in msgs {
                world.resource_mut::<RenderClock>().observe(m.message.tick);
                for removal in &m.message.removals {
                    let wire_id = ReplicatedTypeId(removal.type_id);
                    let Some((_, _, forget_snapshot)) = ingest_table.get(&wire_id) else {
                        continue;
                    };
                    let Some(entity) = world
                        .resource::<crate::replication::entity::NetworkEntityMappings>()
                        .resolve(m.from, removal.entity)
                    else {
                        tracing::warn!(
                            target: "acacia_net::interpolation",
                            "dropping interpolation removal for unmapped network entity {:?}",
                            removal.entity
                        );
                        continue;
                    };
                    forget_snapshot(world, entity);
                }
                ingest_one(world, m.from, m.message.tick, &m.message.entries);
            }
        }
        Source::Inbox(msgs) => {
            for inc in msgs {
                if let Err(error) = apply_standalone_structures(world, inc.from, &inc.message) {
                    tracing::warn!(
                        target: "acacia_net::interpolation",
                        "rejecting standalone interpolation structures from {:?}: {}",
                        inc.from,
                        error
                    );
                    if let Some(net) = world.get_resource::<NetworkSession>() {
                        if let Err(disconnect_error) = net.disconnect(inc.from) {
                            tracing::warn!(
                                target: "acacia_net::interpolation",
                                "failed to enqueue disconnect for {:?}: {}",
                                inc.from,
                                disconnect_error
                            );
                        }
                    }
                    continue;
                }
                world
                    .resource_mut::<RenderClock>()
                    .observe(inc.message.tick);
                ingest_one(world, inc.from, inc.message.tick, &inc.message.entries);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Apply: write the smoothed value onto each entity's component slot.
// ---------------------------------------------------------------------------

/// For every registered interpolated type, iterate every entity in
/// that type's snapshot buffer, sample the smoothed value at
/// `render_tick = latest_server_tick - delay`, and write it onto the
/// entity's component slot.
///
/// When the replication client fan-out resource is installed, replication is
/// the authoritative writer for the live component. In that mode this system
/// leaves components untouched and the render layer should sample the
/// `SnapshotBuffer<T>` directly.
///
/// No-op when no types are registered, the render clock has not yet
/// observed any server tick, or no entities are buffered.
pub fn net_interp_apply(world: &mut World) {
    if world.get_resource::<InterpolationRegistry>().is_none() {
        return;
    }
    if world
        .get_resource::<crate::replication::applied::ReplicationApplied>()
        .is_some()
    {
        return;
    }

    let (delay, cap) = {
        let cfg = match world.get_resource::<InterpolationConfig>() {
            Some(c) => c,
            None => return,
        };
        (cfg.interpolation_delay, cfg.extrapolation_cap)
    };
    let render_tick = {
        let rc = match world.get_resource::<RenderClock>() {
            Some(c) => c,
            None => return,
        };
        if rc.latest_server_tick == 0 {
            // Never observed a server tick: nothing to render.
            return;
        }
        rc.render_tick(delay)
    };

    let apply_table: Vec<crate::interpolation::registry::ApplySampleFn> = world
        .resource::<InterpolationRegistry>()
        .iter()
        .map(|rec| rec.apply_sample.clone())
        .collect();

    for apply in apply_table {
        let _written = apply(world, render_tick, cap);
    }
}

// ---------------------------------------------------------------------------
// Disconnect cleanup.
// ---------------------------------------------------------------------------
//
/// Reset [`RenderClock`] when **any** disconnect event arrives.
///
/// In standalone client mode, remote local entities and their interpolation
/// buffers are scoped to the disconnected peer and are removed at the same
/// time.
pub fn net_interp_handle_disconnect(world: &mut World) {
    let disconnected: Vec<ConnectionId> = match world.read_events::<NetEvent>() {
        Some(events) => events
            .iter()
            .filter_map(|event| match event {
                NetEvent::Disconnected { conn, .. } => Some(*conn),
                _ => None,
            })
            .collect(),
        None => Vec::new(),
    };
    if disconnected.is_empty() {
        return;
    }
    if let Some(rc) = world.get_resource_mut::<RenderClock>() {
        *rc = RenderClock::new();
    }
    if world
        .get_resource::<crate::replication::registry::ReplicationRegistry>()
        .is_some()
    {
        return;
    }
    for peer in disconnected {
        let entities = world
            .get_resource::<crate::replication::entity::NetworkEntityMappings>()
            .map(|mappings| mappings.inbound_pairs(peer, InboundEntityDomain::Components))
            .unwrap_or_default();
        for (network_id, entity) in entities {
            forget_interpolated_entity(world, entity);
            let release = world
                .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                .release_inbound(peer, network_id, InboundEntityDomain::Components);
            match release {
                Ok(release) if release.physical_removed => {
                    world.despawn(entity);
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(
                        target: "acacia_net::interpolation",
                        "failed to release interpolation mapping for {peer:?}/{network_id:?}: {error}"
                    );
                }
            }
        }
    }
}

// Reference the type so `cargo doc` resolves the link in the
// disconnect doc above. (`ConnectionId` is used by the broader spec
// even though this file's reset is conn-agnostic.)
#[allow(dead_code)]
fn _conn_id_doc_anchor(_c: ConnectionId) {}
