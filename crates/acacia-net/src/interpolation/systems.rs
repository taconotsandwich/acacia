//! The two interpolation systems and their named set marker.
//!
//! ## Systems
//!
//! - [`net_interp_ingest`] (Update, set `net_interp`): drains the
//!   client's `Res<NetInbox<ReplicationMessage>>`, decodes each
//!   `full == true` `DeltaEntry` whose wire id is registered as
//!   [`Interpolated`](crate::interpolation::Interpolated), and pushes
//!   the value into the per-type [`SnapshotBuffer<T>`].
//!
//! - [`net_interp_apply`] (Update, set `net_interp`, after ingest):
//!   walks every registered interpolated type and writes the smoothed
//!   value onto each buffered entity's component slot.
//!
//! Both run as exclusive systems on `&mut World`.
//!
//! ## Inbox semantic
//!
//! `Res<NetInbox<ReplicationMessage>>` is a single-consumer drain
//! (see `core/message.rs::NetInbox`). When `InterpolationPlugin` is
//! installed, it **becomes** the canonical drainer. The replication
//! module's `net_apply_client` is a no-op if the inbox is empty, so
//! the two coexist by plugin-add order:
//!
//!   `InterpolationPlugin` -> drains, pushes into per-type buffers.
//!   `ReplicationPlugin::client` -> sees an empty inbox, no-op.
//!
//! For a client that wants *both* the snap path and the interpolated
//! path (e.g. interpolated transform but snap-applied health), add
//! `ReplicationPlugin::client` before `InterpolationPlugin`. The
//! replication apply runs first and applies *all* deltas (including
//! interpolated types' snap value); the interpolation pass then
//! overwrites the interpolated types with the smoothed value on the
//! next `Update`.
//!
//! ## TODO(acacia-ecs)
//!
//! Exclusive systems do not yet honour named-set ordering, so the
//! in-set ordering between ingest and apply is enforced by *insertion
//! order* (the plugin registers ingest first, then apply). The
//! `configure_set_order` call still ships so the day the ECS gains
//! support, this becomes the canonical ordering.

use acacia_core::Entity;
use acacia_ecs::{Phase, ResMut, World};

use crate::core::net::{ConnectionId, NetEvent};
use crate::interpolation::config::{InterpolationConfig, RenderClock};
use crate::interpolation::registry::InterpolationRegistry;
use crate::replication::wire::{ReplicatedTypeId, ReplicationMessage};
use crate::NetInbox;

/// Spec-named system set for the interpolation pass. Lives in `Update`.
pub const NET_INTERP_SET: &str = "net_interp";

// ---------------------------------------------------------------------------
// Ingest: drain the inbox into per-type snapshot buffers.
// ---------------------------------------------------------------------------

/// Drain `Res<NetInbox<ReplicationMessage>>`, advance the
/// [`RenderClock`], and push every `full == true` snapshot whose
/// wire id is registered with [`InterpolationRegistry`] into the
/// per-type [`SnapshotBuffer<T>`](crate::interpolation::SnapshotBuffer).
///
/// Field-mask deltas (`full == false`) are deliberately skipped here
/// — applying a partial delta would require knowing the previous
/// value, which couples interpolation to the replication baseline
/// state. The conservative default is "do nothing on partial delta";
/// interpolation kicks in on the next full snapshot.
pub fn net_interp_ingest(world: &mut World) {
    if world.get_resource::<InterpolationRegistry>().is_none() {
        return;
    }
    if world
        .get_resource::<NetInbox<ReplicationMessage>>()
        .is_none()
    {
        return;
    }

    let messages = world.resource::<NetInbox<ReplicationMessage>>().drain();
    if messages.is_empty() {
        return;
    }

    // Update the render clock.
    {
        let rc = world.resource_mut::<RenderClock>();
        for inc in &messages {
            rc.observe(inc.message.tick);
        }
    }

    // Snapshot the registry's per-type ingest closures so we can
    // release the `&` borrow on the registry before invoking them on
    // `&mut World`.
    let ingest_table: std::collections::HashMap<
        ReplicatedTypeId,
        crate::interpolation::registry::IngestFullFn,
    > = {
        let reg = world.resource::<InterpolationRegistry>();
        reg.iter()
            .map(|rec| (rec.wire_id, rec.ingest_full.clone()))
            .collect()
    };

    for inc in &messages {
        let tick = inc.message.tick;
        for entry in &inc.message.entries {
            if !entry.full {
                continue;
            }
            let wire_id = ReplicatedTypeId(entry.type_id);
            let Some(ingest) = ingest_table.get(&wire_id) else {
                continue;
            };
            let entity = entity_from_bits(entry.entity);
            if let Err(e) = ingest(world, entity, tick, &entry.payload) {
                tracing::warn!(
                    target: "acacia_net::interpolation",
                    "ingest for {:?} (entity={:?}, tick={}): {}",
                    wire_id, entity, tick, e
                );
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
/// No-op when no types are registered, the render clock has not yet
/// observed any server tick, or no entities are buffered.
pub fn net_interp_apply(world: &mut World) {
    if world.get_resource::<InterpolationRegistry>().is_none() {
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
// `SnapshotBuffer<T>` is keyed by `Entity` only — not by
// `ConnectionId`. On the client (the only side that runs
// interpolation), a single connection to the server feeds every
// remote entity. When that connection drops, game code despawns the
// affected entities (driven by the despawn signal the interest
// module emits in W4, or by manual cleanup). The interpolation
// buffers then keep their last-known snapshots until either:
//
// 1. A new `Connected` brings the same entities back (which restarts
//    the buffer with fresh ticks; older entries are overwritten on
//    the next sample because `RenderClock` is reset on disconnect),
//    OR
// 2. Game code calls
//    [`SnapshotBuffer::remove`](crate::interpolation::SnapshotBuffer::remove)
//    explicitly during the despawn handler.
//
// We install a disconnect listener that resets [`RenderClock`] so an
// interpolation pass after a reconnect does not stall on the stale
// "latest server tick" value. The per-type buffers are not dropped
// because the buffer-clearing closures would need to know the wire
// ids of the source connection's entities, which is more state than
// the W5 cut maintains.

/// Reset [`RenderClock`] when **any** disconnect event arrives.
///
/// Does **not** drop per-type `SnapshotBuffer<T>` entries; see the
/// rationale above. Test
/// `disconnect_resets_render_clock_but_keeps_buffers` covers this.
pub fn net_interp_handle_disconnect(world: &mut World) {
    let saw_any: bool = match world.read_events::<NetEvent>() {
        Some(events) => events
            .iter()
            .any(|ev| matches!(ev, NetEvent::Disconnected { .. })),
        None => false,
    };
    if !saw_any {
        return;
    }
    if let Some(rc) = world.get_resource_mut::<RenderClock>() {
        *rc = RenderClock::new();
    }
}

// Reference the type so `cargo doc` resolves the link in the
// disconnect doc above. (`ConnectionId` is used by the broader spec
// even though this file's reset is conn-agnostic.)
#[allow(dead_code)]
fn _conn_id_doc_anchor(_c: ConnectionId) {}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Inverse of the `(index | (generation << 32))` packing the
/// replication wire format uses.
fn entity_from_bits(raw: u64) -> Entity {
    let index = raw as u32;
    let generation = (raw >> 32) as u32;
    Entity::new(index, generation)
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
