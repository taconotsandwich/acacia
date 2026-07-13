//! The two interpolation systems and their named set marker.
//!
//! ## Systems
//!
//! - [`net_interp_ingest`] (Update, set `net_interp`): drains the
//!   client's `Res<NetInbox<ReplicationMessage>>`, consumes each
//!   `DeltaEntry` whose wire id is registered as
//!   [`Interpolated`](crate::interpolation::Interpolated), and pushes
//!   the value into the per-type [`SnapshotBuffer<T>`]. Full entries are
//!   decoded from the payload; delta entries are copied from the component
//!   state already applied by replication.
//!
//! - [`net_interp_apply`] (Update, set `net_interp`, after ingest):
//!   in standalone interpolation mode, walks every registered interpolated
//!   type and writes the smoothed value onto each buffered entity's component
//!   slot. When `ReplicationPlugin::client` is installed, replication owns the
//!   live component and interpolation only maintains snapshot buffers.
//!
//! Both run as exclusive systems on `&mut World`.
//!
//! ## Inbox semantic (W6 INTEGRATION NOTE)
//!
//! `Res<NetInbox<ReplicationMessage>>` is a single-consumer drain
//! (see `core/message.rs::NetInbox`). Two systems want it: the
//! replication client's `net_apply_client` and the interpolation
//! ingest. W6 resolved this collision with explicit fan-out (Option
//! (b) in the integration prompt; see
//! `replication/applied.rs::ReplicationApplied` for the rationale):
//!
//! 1. **When `ReplicationPlugin::client` is installed** it owns the
//!    inbox and re-publishes every applied message into
//!    `Res<ReplicationApplied>`. The interpolation ingest reads from
//!    `ReplicationApplied` (read-only) and does **not** touch the
//!    inbox. The replication apply pass runs in `Update` *before*
//!    the interpolation ingest because the plugins declare
//!    `net_sync -> net_interp`.
//!
//! 2. **When only `InterpolationPlugin` is installed** (no replication
//!    client; standalone interpolation), it drains
//!    `NetInbox<ReplicationMessage>` directly.
//!
//! Test coverage: `tests/integration.rs::replication_plus_interpolation_*`
//! exercises both paths.
//!
//! Ingest and apply share the same set; insertion order within the set is
//! preserved, so ingest runs before apply.

use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::{Phase, ResMut, World};

use crate::core::net::{ConnectionId, Net, NetEvent};
use crate::interpolation::config::{InterpolationConfig, RenderClock};
use crate::interpolation::registry::InterpolationRegistry;
use crate::replication::wire::{
    ReplicatedTypeId, ReplicationMessage, MAX_REPLICATION_ENTRIES_PER_MESSAGE,
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
};
use crate::replication::{InboundEntityDomain, InboundEntityLeaseState};
use crate::NetInbox;

/// Spec-named system set for the interpolation pass. Lives in `Update`.
pub const NET_INTERP_SET: &str = "net_interp";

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

    let source: Source = if let Some(applied) =
        world.get_resource::<crate::replication::applied::ReplicationApplied>()
    {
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
    } else if world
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
    };

    // Snapshot the registry's per-type ingest closures so we can
    // release the `&` borrow on the registry before invoking them on
    // `&mut World`.
    let ingest_table: std::collections::HashMap<
        ReplicatedTypeId,
        (
            crate::interpolation::registry::IngestFullFn,
            crate::interpolation::registry::IngestCurrentFn,
        ),
    > = {
        let reg = world.resource::<InterpolationRegistry>();
        reg.iter()
            .map(|rec| {
                (
                    rec.wire_id,
                    (rec.ingest_full.clone(), rec.ingest_current.clone()),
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
            let Some((ingest_full, ingest_current)) = ingest_table.get(&wire_id) else {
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
                    if let Some(net) = world.get_resource::<Net>() {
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

fn apply_standalone_structures(
    world: &mut World,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<(), String> {
    validate_standalone_structures(world, peer, message)?;

    for network_id in &message.despawns {
        let entity = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unmapped despawn identity {network_id:?}"))?;
        forget_interpolated_entity(world, entity);
        let release = world
            .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
            .release_inbound(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?;
        if release.physical_removed {
            world.despawn(entity);
        }
    }
    let mut spawned = Vec::with_capacity(message.spawns.len());
    for network_id in &message.spawns {
        let state = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?;
        if state == Some(InboundEntityLeaseState::Reserved) {
            let entity = world
                .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                .hydrate_reserved(peer, *network_id, InboundEntityDomain::Components)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("spawn reservation {network_id:?} disappeared"))?;
            spawned.push((
                *network_id,
                entity,
                StandaloneSpawnAcquisition::HydratedReservation,
            ));
            continue;
        }
        let existing = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?;
        let (entity, acquisition) = if let Some(entity) = existing {
            (entity, StandaloneSpawnAcquisition::AddedDomain)
        } else {
            (world.spawn(), StandaloneSpawnAcquisition::CreatedPhysical)
        };
        if let Err(error) = world
            .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
            .insert(peer, *network_id, entity, InboundEntityDomain::Components)
        {
            if acquisition == StandaloneSpawnAcquisition::CreatedPhysical {
                world.despawn(entity);
            }
            rollback_standalone_spawns(world, peer, &spawned);
            return Err(error.to_string());
        }
        spawned.push((*network_id, entity, acquisition));
    }
    Ok(())
}

fn validate_standalone_structures(
    world: &World,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<(), String> {
    if message.entries.len() > MAX_REPLICATION_ENTRIES_PER_MESSAGE {
        return Err("component entry count exceeds the bounded limit".to_owned());
    }
    if message.spawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
        || message.despawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
    {
        return Err("structural entry count exceeds the bounded limit".to_owned());
    }

    let mappings = world
        .get_resource::<crate::replication::entity::NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())?;
    let mut spawns = HashSet::with_capacity(message.spawns.len());
    let mut new_spawn_count = 0usize;
    for network_id in &message.spawns {
        if !spawns.insert(*network_id) {
            return Err(format!("duplicate spawn identity {network_id:?}"));
        }
        match mappings
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {
                return Err(format!(
                    "spawn identity {network_id:?} already owns the component domain"
                ));
            }
            Some(InboundEntityLeaseState::Reserved) | None => {}
        }
        if let Some(entity) = mappings
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
        {
            if !world.is_alive(entity) {
                return Err(format!(
                    "spawn identity {network_id:?} resolves to dead local entity {entity:?}"
                ));
            }
        } else {
            new_spawn_count += 1;
        }
    }

    let mut despawns = HashSet::with_capacity(message.despawns.len());
    let mut removed_physical_count = 0usize;
    for network_id in &message.despawns {
        if !despawns.insert(*network_id) {
            return Err(format!("duplicate despawn identity {network_id:?}"));
        }
        if spawns.contains(network_id) {
            return Err(format!(
                "identity {network_id:?} is both spawned and despawned"
            ));
        }
        match mappings
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(format!(
                    "reserved identity {network_id:?} cannot despawn before hydration"
                ));
            }
            None => {
                return Err(format!(
                    "despawn identity {network_id:?} has no component-domain lease"
                ));
            }
        }
        let entity = mappings
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("despawn identity {network_id:?} is not mapped"))?;
        if !world.is_alive(entity) {
            return Err(format!(
                "despawn identity {network_id:?} resolves to dead local entity {entity:?}"
            ));
        }
        removed_physical_count += usize::from(
            mappings
                .inbound_release_removes_physical(
                    peer,
                    *network_id,
                    InboundEntityDomain::Components,
                )
                .map_err(|error| error.to_string())?,
        );
    }

    let mut component_keys = HashSet::with_capacity(message.entries.len());
    let mut hydrated = HashSet::with_capacity(message.spawns.len());
    for entry in &message.entries {
        if !component_keys.insert((entry.entity, entry.type_id)) {
            return Err(format!(
                "duplicate component identity ({:?}, 0x{:016x})",
                entry.entity, entry.type_id
            ));
        }
        if despawns.contains(&entry.entity) {
            return Err(format!(
                "despawn identity {:?} also carries component state",
                entry.entity
            ));
        }
        if spawns.contains(&entry.entity) {
            if !entry.full {
                return Err(format!(
                    "spawn identity {:?} carries a delta before hydration",
                    entry.entity
                ));
            }
            hydrated.insert(entry.entity);
            continue;
        }
        match mappings
            .inbound_state(peer, entry.entity, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(format!(
                    "reserved identity {:?} carries state without a spawn",
                    entry.entity
                ));
            }
            None => {
                return Err(format!(
                    "component identity {:?} has no component-domain lease",
                    entry.entity
                ));
            }
        }
        let entity = mappings
            .resolve_inbound(peer, entry.entity)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("component identity {:?} is not mapped", entry.entity))?;
        if !world.is_alive(entity) {
            return Err(format!(
                "component identity {:?} resolves to dead local entity {entity:?}",
                entry.entity
            ));
        }
    }
    if let Some(unhydrated) = spawns.difference(&hydrated).next() {
        return Err(format!(
            "spawn identity {unhydrated:?} has no full component hydration"
        ));
    }

    mappings
        .check_capacity(peer, new_spawn_count.saturating_sub(removed_physical_count))
        .map_err(|error| error.to_string())
}

fn rollback_standalone_spawns(
    world: &mut World,
    peer: ConnectionId,
    spawned: &[(
        crate::replication::entity::NetworkEntityId,
        Entity,
        StandaloneSpawnAcquisition,
    )],
) {
    for (network_id, entity, acquisition) in spawned {
        match acquisition {
            StandaloneSpawnAcquisition::HydratedReservation => {
                let restored = world
                    .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                    .restore_reservation(peer, *network_id, InboundEntityDomain::Components);
                debug_assert_eq!(restored, Ok(true));
            }
            StandaloneSpawnAcquisition::AddedDomain
            | StandaloneSpawnAcquisition::CreatedPhysical => {
                let release = world
                    .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                    .release_inbound(peer, *network_id, InboundEntityDomain::Components)
                    .expect("standalone component-domain spawn exists during rollback");
                if release.physical_removed {
                    world.despawn(*entity);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StandaloneSpawnAcquisition {
    HydratedReservation,
    AddedDomain,
    CreatedPhysical,
}

fn forget_interpolated_entity(world: &mut World, entity: Entity) {
    let forgetters: Vec<crate::interpolation::registry::ForgetEntityFn> = world
        .resource::<InterpolationRegistry>()
        .iter()
        .map(|record| record.forget_entity.clone())
        .collect();
    for forget in forgetters {
        forget(world, entity);
    }
}

// ---------------------------------------------------------------------------
// Marker-set registration helper.
// ---------------------------------------------------------------------------

/// Marker system for the `net_interp` named set inside `Update`.
fn net_interp_marker(_: ResMut<RenderClock>) {}

pub(crate) fn register_net_interp_marker(app: &mut acacia_app::App) {
    app.schedule
        .add_system_to_set(Phase::Update, NET_INTERP_SET, net_interp_marker);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replication::entity::{NetworkEntityId, NetworkEntityMappings};
    use crate::replication::wire::DeltaEntry;

    fn world_with_mappings() -> World {
        let mut world = World::new();
        world.insert_resource(NetworkEntityMappings::new());
        world
    }

    #[test]
    fn standalone_duplicate_despawn_is_rejected_before_mutation() {
        let mut world = world_with_mappings();
        let peer = ConnectionId(1);
        let id = NetworkEntityId::new(1).unwrap();
        let entity = world.spawn();
        world
            .resource_mut::<NetworkEntityMappings>()
            .insert(peer, id, entity, InboundEntityDomain::Components)
            .unwrap();
        let message = ReplicationMessage {
            tick: 1,
            spawns: Vec::new(),
            despawns: vec![id, id],
            entries: Vec::new(),
        };

        assert!(apply_standalone_structures(&mut world, peer, &message).is_err());
        assert_eq!(
            world.resource::<NetworkEntityMappings>().resolve(peer, id),
            Some(entity)
        );
        assert!(world.is_alive(entity));
    }

    #[test]
    fn standalone_spawn_hydrates_reserved_local_entity() {
        let mut world = world_with_mappings();
        let peer = ConnectionId(2);
        let id = NetworkEntityId::new(1).unwrap();
        let entity = world.spawn();
        world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(peer, id, entity, InboundEntityDomain::Components)
            .unwrap();
        let message = ReplicationMessage {
            tick: 1,
            spawns: vec![id],
            despawns: Vec::new(),
            entries: vec![DeltaEntry {
                entity: id,
                type_id: 1,
                full: true,
                payload: Vec::new(),
            }],
        };

        apply_standalone_structures(&mut world, peer, &message).unwrap();
        assert_eq!(
            world.resource::<NetworkEntityMappings>().resolve(peer, id),
            Some(entity)
        );
        assert_eq!(
            world.resource::<NetworkEntityMappings>().inbound_state(
                peer,
                id,
                InboundEntityDomain::Components
            ),
            Ok(Some(InboundEntityLeaseState::Active))
        );
    }
}
