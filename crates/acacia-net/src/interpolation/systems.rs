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

    // Update the render clock.
    {
        let rc = world.resource_mut::<RenderClock>();
        match &source {
            Source::FanOut(msgs) => {
                for m in msgs {
                    rc.observe(m.message.tick);
                }
            }
            Source::Inbox(msgs) => {
                for inc in msgs {
                    rc.observe(inc.message.tick);
                }
            }
        }
    }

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
    let ingest_one =
        |world: &mut World, tick: u32, entries: &[crate::replication::wire::DeltaEntry]| {
            for entry in entries {
                let wire_id = ReplicatedTypeId(entry.type_id);
                let Some((ingest_full, ingest_current)) = ingest_table.get(&wire_id) else {
                    continue;
                };
                let entity = entity_from_bits(entry.entity);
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
                ingest_one(world, m.message.tick, &m.message.entries);
            }
        }
        Source::Inbox(msgs) => {
            for inc in msgs {
                ingest_one(world, inc.message.tick, &inc.message.entries);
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
