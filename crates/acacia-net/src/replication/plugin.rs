//! `ReplicationPlugin` -- composes on top of `NetPlugin` and adds the
//! replication wire types, registry, and systems.
//!
//! Usage:
//!
//! ```ignore
//! let mut plugin = NetPlugin::new()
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

use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeReader, Component, Phase, World};
use serde::{Serialize, de::DeserializeOwned};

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
    /// Append the full postcard encoding of `self` to `out`. Callers clear
    /// `out` first when they want a fresh encoding.
    fn encode_full_into(&self, out: &mut Vec<u8>);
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
        app.add_resource(crate::replication::systems::ReplicationBudgets::default());
        if app
            .world
            .get_resource::<crate::replication::entity::NetworkEntityMappings>()
            .is_none()
        {
            app.add_resource(crate::replication::entity::NetworkEntityMappings::new());
        }
        if self.role == ReplicationRole::Server
            && app
                .world
                .get_resource::<crate::replication::entity::NetworkEntityRegistry>()
                .is_none()
        {
            app.add_resource(crate::replication::entity::NetworkEntityRegistry::new());
        }
        // Persistent encoded membership lets unchanged rows skip re-encoding.
        app.add_resource(crate::replication::systems::ReplicationState::new());
        app.add_resource(crate::replication::systems::ReplicationRemovals::default());
        app.add_resource(crate::replication::systems::ReplicationChangeReader(
            ChangeReader::from_start(),
        ));

        // Build & install the registry.
        let mut registry = ReplicationRegistry::new();
        let drained: Vec<ReplicatedTypeRecord> = self
            .types
            .lock()
            .expect("replication types poisoned")
            .drain(..)
            .collect();
        for rec in drained {
            if self.role == ReplicationRole::Server {
                let component = rec.rust_type_id;
                app.world.on_remove(
                    component,
                    ComponentHook {
                        label: "replication_membership_removed",
                        callback: Arc::new(move |world, entity| {
                            if let Some(removals) = world.get_resource_mut::<
                                crate::replication::systems::ReplicationRemovals,
                            >() {
                                removals.record(entity, component);
                            }
                        }),
                    },
                );
            }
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
                app.add_exclusive_system_to_set(
                    Phase::EarlyUpdate,
                    "net_sync",
                    systems::net_recv_disconnect_client,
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

    // encode_full: (world, entity, out) -> bool
    let encode_full: crate::replication::registry::EncodeFullFn =
        Arc::new(|world: &World, entity: Entity, out: &mut Vec<u8>| {
            let Some(val) = world.get_component::<T>(entity) else {
                return false;
            };
            val.encode_full_into(out);
            true
        });

    // encode_delta: (world, entity, baseline_bytes) -> Option<Vec<u8>>
    let encode_delta: crate::replication::registry::EncodeDeltaFn =
        Arc::new(|world: &World, entity: Entity, baseline_bytes: &[u8]| {
            let val = world.get_component::<T>(entity)?;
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

    let prepare_full: crate::replication::registry::PrepareFullFn = Arc::new(|bytes: &[u8]| {
        let value: T = T::decode_full(bytes)
            .map_err(|error| format!("decode_full({}): {error}", T::wire_type_name()))?;
        let apply: crate::replication::registry::PreparedComponentApply =
            Box::new(move |world, entity| {
                world.insert(entity, value);
            });
        Ok(apply)
    });

    let prepare_delta: crate::replication::registry::PrepareDeltaFn =
        Arc::new(|world: &World, entity: Entity, bytes: &[u8]| {
            let mut value = world
                .get_component::<T>(entity)
                .map(|value| value.clone())
                .ok_or_else(|| {
                    format!(
                        "prepare_delta({}): {:?} has no {} component",
                        T::wire_type_name(),
                        entity,
                        T::wire_type_name()
                    )
                })?;
            value
                .apply_delta(bytes)
                .map_err(|error| format!("prepare_delta({}): {error}", T::wire_type_name()))?;
            let apply: crate::replication::registry::PreparedComponentApply =
                Box::new(move |world, entity| {
                    world.insert(entity, value);
                });
            Ok(apply)
        });

    ReplicatedTypeRecord {
        wire_id,
        rust_type_id,
        type_name,
        encode_full,
        encode_delta,
        prepare_full,
        prepare_delta,
    }
}
