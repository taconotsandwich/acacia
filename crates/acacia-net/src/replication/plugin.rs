//! `ReplicationPlugin` -- composes on top of `NetPlugin` and adds the
//! replication wire types, registry, and systems.
//!
//! Usage:
//!
//! ```ignore
//! let mut plugin = NetPlugin::new()
//!     .transport(TransportChoice::QuicListen(addr))
//!     .same_thread();
//! let rep = ReplicationPlugin::server(&plugin);
//! rep.replicate::<Health>();
//! rep.replicate::<Velocity>();
//! app.add_plugin(plugin);
//! app.add_plugin(rep);
//! ```
//!
//! The plugin opens two internal channels: `ReplicationMessage` and
//! `ReplicationAck`. Both run on `ReliableOrdered` because dropped deltas
//! invalidate baselines. Spec leaves the channel kind up to the
//! implementation (5h:525).

use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Component, Phase};
use serde::{de::DeserializeOwned, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::plugin::{NetPlugin, SenderHandle};
use crate::replication::acks::{ClientAckCursor, ReplicationAcks};
use crate::replication::registry::{ReplicatedTypeRecord, ReplicationRegistry};
use crate::replication::systems;
use crate::replication::ticks::{ReplicationClock, ReplicationTicks};
use crate::replication::wire::{ReplicationAck, ReplicationMessage};

/// The trait every replicated component implements. Provided by the
/// `#[derive(Replicated)]` macro.
pub trait Replicated: Sized + Send + Sync + 'static + Serialize + DeserializeOwned {
    fn wire_id() -> crate::replication::wire::ReplicatedTypeId;
    fn wire_type_name() -> &'static str;
    fn field_count() -> usize;
    fn field_names() -> &'static [&'static str];
    fn encode_full(&self) -> Vec<u8>;
    fn decode_full(bytes: &[u8]) -> Result<Self, String>;
    /// Encode a per-field delta of `self` vs `baseline`. Returns `None` if
    /// `self == baseline` (no work to send).
    fn encode_delta(&self, baseline: &Self) -> Option<Vec<u8>>;
    /// Apply a per-field delta on top of `self`.
    fn apply_delta(&mut self, bytes: &[u8]) -> Result<(), String>;
}

/// Role this plugin instance plays in the network topology. Both sides run
/// the same code, but only the server side authoritatively emits deltas
/// (clients still emit acks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplicationRole {
    /// Authoritative server: runs `net_sync` to emit deltas, drains acks.
    Server,
    /// Client: applies incoming deltas, sends acks.
    Client,
}

/// Builder. Plug into an `App` after `NetPlugin` has been added.
pub struct ReplicationPlugin {
    role: ReplicationRole,
    msg_handle: SenderHandle<ReplicationMessage>,
    ack_handle: SenderHandle<ReplicationAck>,
    types: Mutex<Vec<ReplicatedTypeRecord>>,
    /// Components that, on the receiving side, must be auto-spawned (i.e.
    /// the client doesn't know the entity yet). For W4 the receiver expects
    /// entities to be pre-spawned with matching `Entity` bits; the auto-
    /// spawn flag stays as a Tentative TODO -- see spec 5h:660.
    _phantom: PhantomData<()>,
}

impl ReplicationPlugin {
    /// Construct for the server side. Opens `ReplicationMessage` outbound +
    /// `ReplicationAck` inbound on the underlying `NetPlugin`.
    ///
    /// We use `bidir` for both directions on each role: the runtime only
    /// uses the half it needs, but a `SenderHandle<T>` always has a slot
    /// even if we never call `.send()`. This avoids the W3 quirk where
    /// `send::<T>` and `recv::<T>` for the same `T` are two separate
    /// registrations with different invariants.
    pub fn server(plugin: &NetPlugin) -> Self {
        let msg = plugin.bidir::<ReplicationMessage>(ChannelKind::ReliableOrdered);
        let ack = plugin.bidir::<ReplicationAck>(ChannelKind::ReliableOrdered);
        Self {
            role: ReplicationRole::Server,
            msg_handle: msg,
            ack_handle: ack,
            types: Mutex::new(Vec::new()),
            _phantom: PhantomData,
        }
    }

    /// Construct for the client side. Opens `ReplicationMessage` inbound +
    /// `ReplicationAck` outbound. Both are wired bidirectionally to share
    /// channels and avoid double-registration.
    pub fn client(plugin: &NetPlugin) -> Self {
        let msg = plugin.bidir::<ReplicationMessage>(ChannelKind::ReliableOrdered);
        let ack = plugin.bidir::<ReplicationAck>(ChannelKind::ReliableOrdered);
        Self {
            role: ReplicationRole::Client,
            msg_handle: msg,
            ack_handle: ack,
            types: Mutex::new(Vec::new()),
            _phantom: PhantomData,
        }
    }

    /// Register a `Replicated + Component` type. Call once per replicated
    /// type *before* `app.add_plugin(rep)`.
    pub fn replicate<T>(&self) -> &Self
    where
        T: Replicated + Component + Clone,
    {
        let rec = build_record::<T>();
        self.types
            .lock()
            .expect("replication types poisoned")
            .push(rec);
        self
    }
}

impl Plugin for ReplicationPlugin {
    fn build(&self, app: &mut App) {
        // 1) Resolve the typed senders. They should be wired by NetPlugin::build
        //    which the caller must have added before us.
        let msg_sender = self.msg_handle.get();
        let ack_sender = self.ack_handle.get();

        // 2) Install resources.
        app.add_resource(ReplicationClock::new());
        app.add_resource(ReplicationTicks::new());
        app.add_resource(ReplicationAcks::new());
        app.add_resource(ClientAckCursor::new());
        // W8.5 fix A4: cache encode_full output per (entity, component) so
        // unchanged rows skip re-encoding each tick. See
        // `replication/systems.rs::EncodeFullCache`.
        app.add_resource(crate::replication::systems::EncodeFullCache::new());
        // W9 C-B4: register a dedicated change-detection consumer. The
        // executor clears per-consumer bits *after the consumer's system
        // runs* (see `acacia-ecs::schedule::executor`); reading
        // `dirty_bits_all` and ORing across every consumer breaks the
        // moment any sibling consumer of a replicated component clears
        // its own bit before LateUpdate (W4.5 escalation A2 / W9 C-B4).
        //
        // We register `"acacia_net::replication"` and read *only* that
        // slot during `net_sync_server`. Because the only system that
        // declares this consumer id in its `consumer_ids()` set is the
        // marker we install at the end of LateUpdate (`net_flush`),
        // sibling systems' clears do not touch our slot.
        {
            let consumer_id = app.world.register_consumer("acacia_net::replication");
            app.add_resource(crate::replication::systems::ReplicationConsumer(
                consumer_id,
            ));
        }

        // Build & install the registry.
        let mut registry = ReplicationRegistry::new();
        let drained: Vec<ReplicatedTypeRecord> = self
            .types
            .lock()
            .expect("replication types poisoned")
            .drain(..)
            .collect();
        for rec in drained {
            // Mirror wire->rust into the ticks resource for the client apply
            // path.
            {
                let ticks = app.world.resource_mut::<ReplicationTicks>();
                ticks.register_wire_id(rec.wire_id, rec.rust_type_id);
            }
            registry.insert(rec);
        }
        app.add_resource(registry);

        // Keep senders alive as resources too (already added by NetPlugin
        // via .send::<T>(); we don't need to re-add them).
        let _ = msg_sender;
        let _ = ack_sender;

        // 3) Install systems.
        match self.role {
            ReplicationRole::Server => {
                app.add_exclusive_system_to_set(
                    Phase::LateUpdate,
                    "net_sync",
                    systems::net_sync_server,
                );
                app.add_exclusive_system_to_set(
                    Phase::EarlyUpdate,
                    "net_sync",
                    systems::net_recv_acks,
                );
                // Per-connection cleanup on disconnect (W4.5 B2):
                // drops `ReplicationAcks::by_conn[conn]` for departed clients.
                app.add_exclusive_system_to_set(
                    Phase::EarlyUpdate,
                    "net_sync",
                    systems::net_recv_disconnect,
                );
            }
            ReplicationRole::Client => {
                // W6 INTEGRATION NOTE: install the per-frame fan-out
                // resource and the LateUpdate clear system. The apply
                // system populates it; interpolation / prediction
                // bridge read it. See `replication/applied.rs`.
                app.add_resource(crate::replication::applied::ReplicationApplied::new());
                app.add_exclusive_system_to_set(
                    Phase::Update,
                    "net_sync",
                    systems::net_apply_client,
                );
                app.add_exclusive_system_to_set(
                    Phase::LateUpdate,
                    "net_sync",
                    systems::net_send_acks,
                );
                app.add_exclusive_system_to_set(
                    Phase::LateUpdate,
                    "net_sync",
                    crate::replication::applied::clear_replication_applied,
                );
            }
        }

        // 4) Register the spec-named system set marker.
        systems::register_net_sync_marker(app);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", "net_sync");
    }
}

// ---------------------------------------------------------------------------
// Internal: build a type-erased ReplicatedTypeRecord from a concrete T.
// ---------------------------------------------------------------------------

fn build_record<T>() -> ReplicatedTypeRecord
where
    T: Replicated + Component + Clone,
{
    let wire_id = T::wire_id();
    let rust_type_id = ComponentTypeId::of::<T>();
    let type_name = T::wire_type_name();

    // encode_full: ptr -> Vec<u8>
    let encode_full: crate::replication::registry::EncodeFullFn = Arc::new(|ptr: *const u8| {
        // SAFETY: ptr points to a valid T as guaranteed by the caller.
        let val: &T = unsafe { &*(ptr as *const T) };
        val.encode_full()
    });

    // encode_delta: (ptr, baseline_bytes) -> Option<Vec<u8>>
    let encode_delta: crate::replication::registry::EncodeDeltaFn =
        Arc::new(|ptr: *const u8, baseline_bytes: &[u8]| {
            let val: &T = unsafe { &*(ptr as *const T) };
            let baseline = match T::decode_full(baseline_bytes) {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "encode_delta: baseline decode failed: {}",
                        e
                    );
                    // Fall back to encoding "everything differs" by passing
                    // a default-ish value -- but T isn't Default, so we
                    // return None which causes a full snapshot to be sent
                    // on the next pass.
                    return None;
                }
            };
            val.encode_delta(&baseline)
        });

    // apply_full: (world, entity, bytes) -> Result
    let apply_full: crate::replication::registry::ApplyFullFn = Arc::new(
        |world: &mut acacia_ecs::World, entity: Entity, bytes: &[u8]| {
            let value: T = T::decode_full(bytes)
                .map_err(|e| format!("apply_full({}): {}", T::wire_type_name(), e))?;
            apply_full_value::<T>(world, entity, value)
        },
    );

    // apply_delta: (world, entity, bytes) -> Result
    let apply_delta: crate::replication::registry::ApplyDeltaFn = Arc::new(
        |world: &mut acacia_ecs::World, entity: Entity, bytes: &[u8]| {
            apply_delta_bytes::<T>(world, entity, bytes)
        },
    );

    ReplicatedTypeRecord {
        wire_id,
        rust_type_id,
        type_name,
        encode_full,
        encode_delta,
        apply_full,
        apply_delta,
    }
}

/// Insert (or overwrite) a `T` on `entity`. If the entity is not currently
/// alive on this side, reserve a slot matching its `Entity` bits. For W4 we
/// expect the receiver to have already spawned matching entities (see the
/// integration test); this helper is the lowest-friction path.
fn apply_full_value<T>(
    world: &mut acacia_ecs::World,
    entity: Entity,
    value: T,
) -> Result<(), String>
where
    T: Replicated + Component + Clone,
{
    if !world.is_alive(entity) {
        return Err(format!(
            "apply_full({}): receiver has no entity {:?}; W4 requires pre-spawn",
            T::wire_type_name(),
            entity
        ));
    }
    world.insert(entity, value);
    Ok(())
}

/// Apply a field-mask delta on top of an existing `T` on `entity`.
fn apply_delta_bytes<T>(
    world: &mut acacia_ecs::World,
    entity: Entity,
    bytes: &[u8],
) -> Result<(), String>
where
    T: Replicated + Component,
{
    if !world.is_alive(entity) {
        return Err(format!(
            "apply_delta({}): receiver has no entity {:?}",
            T::wire_type_name(),
            entity
        ));
    }
    let current = world.get_component_mut::<T>(entity).ok_or_else(|| {
        format!(
            "apply_delta({}): {:?} has no {} component yet (expected a prior full snapshot)",
            T::wire_type_name(),
            entity,
            T::wire_type_name()
        )
    })?;
    current.apply_delta(bytes)
}
