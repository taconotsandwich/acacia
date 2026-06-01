//! Prediction <-> Replication bridge (W6).
//!
//! # W6 INTEGRATION NOTE: ServerSnapshot<S> vs ReplicationMessage
//!
//! The two modules ship parallel wire universes:
//! - `replication::ReplicationMessage` carries per-tick per-entity per-
//!   component deltas (or full snapshots) but has no
//!   `last_processed_input`.
//! - `prediction::ServerSnapshot<S>` carries `last_processed_input` and
//!   `state: S` but has no `tick`/baselining.
//!
//! W6 picks **Option (b)** from the integration prompt: keep both wire
//! types, ship a client-side bridge that constructs a `ServerSnapshot<S>`
//! from the latest applied `ReplicationMessage` for the predicted
//! entity. Option (a) (unify) would require:
//!   - Adding an optional `last_processed_input` to
//!     `ReplicationMessage`, breaking the wire-format snapshot lock.
//!   - Per-component coupling between authority's input handling and
//!     replication's outbound batching (an `S` is game-defined; it is
//!     not necessarily the union of registered `Replicated` types).
//!   - Removing the existing standalone `ServerSnapshot<S>` channel
//!     used by tests in `prediction/systems.rs`.
//!
//! Option (b) is small, opt-in, and additive:
//!   - Add a tiny `PredictionInputAck` message (server -> client,
//!     `Unreliable`) carrying the latest `last_processed_input` for the
//!     owner of a `NetworkOwner`-tagged entity.
//!   - Add [`PredictionReplicationBridge<S>`] plugin on the client. It
//!     reads `Res<ReplicationApplied>` (the W6 fan-out) and the latest
//!     `PredictionInputAck`, then synthesizes `ServerSnapshot<S>` and
//!     pushes it into `NetInbox<ServerSnapshot<S>>`. The existing
//!     `net_reconcile_system::<S>` then snaps + re-applies as before.
//!
//! The extraction `Fn(&World, Entity) -> Option<S>` is user-provided
//! because `S` is game-defined (e.g. "x and y from `Position`, `hp` from
//! `Health`") and may be a derived view of multiple components, not a
//! direct map of one `Replicated` type.
//!
//! # When to use
//!
//! Use this bridge when:
//! - The server uses replication to ship the predicted entity's
//!   component state (it usually does — predicted entities are also
//!   visible to other clients).
//! - You don't want to *also* send a separate `ServerSnapshot<S>`
//!   stream on a parallel channel.
//!
//! When the game has reasons to ship `S` independently (e.g. derived
//! state not stored in any single `Replicated` component, or a tighter
//! per-tick budget on the snapshot channel), keep using the
//! `PredictionPlugin::register_net` path and skip this bridge — the
//! two coexist cleanly.

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_core::{Entity, Resource};
use acacia_ecs::{Phase, World};
use serde::{Deserialize, Serialize};

use crate::core::channel::ChannelKind;
use crate::core::message::{MessageTypeId, NetInbox, NetIncoming, NetMessage};
use crate::core::net::ConnectionId;
use crate::core::plugin::NetPlugin;
use crate::prediction::predicted::Predicted;
use crate::prediction::seq::InputSeq;
use crate::prediction::snapshot::ServerSnapshot;
use crate::replication::applied::ReplicationApplied;

// ---------------------------------------------------------------------------
// PredictionInputAck wire type
// ---------------------------------------------------------------------------

/// Tiny server->client message carrying the latest input sequence the
/// server has processed for the recipient.
///
/// W6 INTEGRATION NOTE: this is the side-channel that lets the
/// replication-bridged reconciliation path know "what does the
/// server's view of `last_processed_input` look like right now". The
/// server emits it once per tick to each owning client; the client
/// stashes the latest into [`LatestProcessedInput`] and the bridge
/// pairs it with the latest `ReplicationApplied` to synthesize a
/// `ServerSnapshot<S>` for the prediction reconciler.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PredictionInputAck {
    pub last_processed_input: InputSeq,
}

impl NetMessage for PredictionInputAck {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path(
            "acacia_net::prediction::bridge",
            "PredictionInputAck",
            0xa1ec_1a5e_ed5f_0010,
        )
    }
    fn type_name() -> &'static str {
        "PredictionInputAck"
    }
}

// ---------------------------------------------------------------------------
// LatestProcessedInput resource
// ---------------------------------------------------------------------------

/// Client-side stash: the latest `PredictionInputAck::last_processed_input`
/// the bridge has observed. The bridge reads this to label the
/// synthesized `ServerSnapshot<S>` it produces from
/// `ReplicationApplied`.
#[derive(Default)]
pub struct LatestProcessedInput {
    pub seq: Option<InputSeq>,
}

impl LatestProcessedInput {
    pub fn new() -> Self {
        Self { seq: None }
    }
}

impl Resource for LatestProcessedInput {}

/// `EarlyUpdate` system on the client: drain
/// `NetInbox<PredictionInputAck>` and stash the highest-`seq` value
/// into [`LatestProcessedInput`]. Wraparound-safe via
/// `InputSeq::cmp_wrapping`.
pub fn net_drain_prediction_input_ack(world: &mut World) {
    if world
        .get_resource::<NetInbox<PredictionInputAck>>()
        .is_none()
    {
        return;
    }
    let incoming = world.resource::<NetInbox<PredictionInputAck>>().drain();
    if incoming.is_empty() {
        return;
    }
    let highest: Option<InputSeq> = incoming
        .iter()
        .map(|inc| inc.message.last_processed_input)
        .max_by(|a, b| a.cmp_wrapping(*b));
    if let Some(seq) = highest {
        if world.get_resource::<LatestProcessedInput>().is_none() {
            world.insert_resource(LatestProcessedInput::new());
        }
        let stash = world.resource_mut::<LatestProcessedInput>();
        match stash.seq {
            Some(prev) if !matches!(seq.cmp_wrapping(prev), std::cmp::Ordering::Greater) => {}
            _ => {
                stash.seq = Some(seq);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PredictionReplicationBridge plugin
// ---------------------------------------------------------------------------

/// Extractor closure type: given the client world and the predicted
/// entity, build the predicted-state value `S` from its currently-
/// replicated components.
///
/// Returns `None` when the entity is not alive or the components
/// needed to construct `S` are not present yet. The bridge then
/// silently skips this tick (the regular `ServerSnapshot<S>` channel,
/// if any, still works).
pub type StateExtractor<S> = Arc<dyn Fn(&World, Entity) -> Option<S> + Send + Sync>;

/// Client-side bridge plugin: synthesizes `ServerSnapshot<S>` from
/// the latest applied `ReplicationMessage` for the predicted entity.
///
/// Adds an exclusive system in `Update` that runs **after**
/// `net_apply_client` and **before** `net_reconcile_system::<S>`
/// (within the same `Update` phase, this is achieved by plugin-add
/// order: install `ReplicationPlugin::client` first, then
/// `PredictionReplicationBridge<S>`, then prediction's reconcile
/// system).
///
/// W6 INTEGRATION NOTE: see the module-level doc for the design
/// rationale and the Option (b) choice.
pub struct PredictionReplicationBridge<S>
where
    S: Predicted + NetMessage + Clone,
{
    extractor: Mutex<Option<StateExtractor<S>>>,
    /// The predicted entity on the client. Usually `PredictionPlugin::entity`.
    predicted_entity: acacia_core::Entity,
    /// Channel for the inbound `PredictionInputAck` side-channel. Default
    /// `Unreliable`.
    input_ack_channel: ChannelKind,
    _marker: PhantomData<fn(S)>,
}

impl<S> PredictionReplicationBridge<S>
where
    S: Predicted + NetMessage + Clone,
{
    /// Construct with the predicted entity (must match
    /// `PredictionPlugin::entity`) and a user-provided extractor that
    /// builds `S` from the world for that entity.
    pub fn new<F>(predicted_entity: acacia_core::Entity, extractor: F) -> Self
    where
        F: Fn(&World, Entity) -> Option<S> + Send + Sync + 'static,
    {
        Self {
            extractor: Mutex::new(Some(Arc::new(extractor))),
            predicted_entity,
            input_ack_channel: ChannelKind::Unreliable,
            _marker: PhantomData,
        }
    }

    /// Override the channel the input ack rides on. Must match the
    /// server-side emitter.
    pub fn input_ack_channel(mut self, kind: ChannelKind) -> Self {
        self.input_ack_channel = kind;
        self
    }

    /// Register the inbound side with the net plugin. Call BEFORE
    /// `app.add_plugin(net_plugin)`.
    pub fn register_net(self, net: &NetPlugin) -> Self {
        net.recv::<PredictionInputAck>(self.input_ack_channel);
        self
    }
}

impl<S> Plugin for PredictionReplicationBridge<S>
where
    S: Predicted + NetMessage + Clone,
{
    fn build(&self, app: &mut App) {
        let extractor = self
            .extractor
            .lock()
            .expect("bridge extractor poisoned")
            .take()
            .expect("PredictionReplicationBridge::build called twice");
        let predicted = self.predicted_entity;

        // If no inbox for the prediction snapshot exists, install one
        // so the bridge has a sink. Normally `PredictionPlugin::register_net`
        // already installed it; if the user wired the bridge *without*
        // calling register_net for `ServerSnapshot<S>` on the same
        // NetPlugin, we need a local-only inbox so the reconcile system
        // still has something to drain. We use the same `NetInbox::new()`
        // ctor the runtime uses.
        if app
            .world
            .get_resource::<NetInbox<ServerSnapshot<S>>>()
            .is_none()
        {
            // Reflective install via the test/escape-hatch ctor on
            // NetInbox (intentionally crate-internal so we can produce
            // standalone inboxes for bridge synthesis).
            app.add_resource(NetInbox::<ServerSnapshot<S>>::new());
        }

        // Resources used by the EarlyUpdate prediction ack drainer.
        if app.world.get_resource::<LatestProcessedInput>().is_none() {
            app.add_resource(LatestProcessedInput::new());
        }

        // EarlyUpdate: drain inbound PredictionInputAck into the stash.
        app.add_exclusive_system_to_set(
            Phase::EarlyUpdate,
            "net_predict",
            net_drain_prediction_input_ack,
        );
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", "net_predict");

        // Update: read ReplicationApplied + LatestProcessedInput,
        // synthesize ServerSnapshot<S> into the prediction inbox.
        let extractor_clone = extractor.clone();
        app.add_exclusive_system_to_set(Phase::Update, "net_predict", move |world: &mut World| {
            synthesize_server_snapshot::<S>(world, predicted, &extractor_clone);
        });
        app.schedule
            .configure_set_order(Phase::Update, "net_sync", "net_predict");
    }
}

/// Read the latest applied replication message for `predicted_entity`
/// and (if a `LatestProcessedInput` is available) push a synthesized
/// `ServerSnapshot<S>` into the prediction inbox.
///
/// This is the meat of the bridge. It runs in `Update` after
/// `net_apply_client` via the `net_sync -> net_predict` set order.
fn synthesize_server_snapshot<S>(
    world: &mut World,
    predicted: acacia_core::Entity,
    extractor: &StateExtractor<S>,
) where
    S: Predicted + NetMessage + Clone,
{
    // Is there a fan-out resource? If not, there is nothing to bridge.
    if world.get_resource::<ReplicationApplied>().is_none() {
        return;
    }
    // Snapshot what we need without holding overlapping borrows.
    let has_message = {
        let applied = world.resource::<ReplicationApplied>();
        !applied.is_empty()
    };
    if !has_message {
        return;
    }
    // We only emit one synthesized snapshot per frame regardless of
    // how many messages were applied — the reconcile system already
    // collapses to the highest `last_processed_input`. Pull the
    // freshest extractable state.
    let state: S = match extractor(world, predicted) {
        Some(s) => s,
        None => return,
    };

    let last_processed = match world.get_resource::<LatestProcessedInput>() {
        Some(stash) => match stash.seq {
            Some(s) => s,
            // No input ack yet: use 0 as a conservative "nothing yet"
            // marker. The reconcile system tolerates this — it will
            // just drop nothing from the input buffer and snap to the
            // server state, which is bit-identical to a match in the
            // common no-divergence case.
            None => InputSeq(0),
        },
        None => InputSeq(0),
    };

    // The originating connection: the freshest applied message's `from`.
    let conn = {
        let applied = world.resource::<ReplicationApplied>();
        applied
            .iter()
            .last()
            .map(|m| m.from)
            .unwrap_or(ConnectionId(0))
    };

    let inbox_handle: Arc<Mutex<VecDeque<NetIncoming<ServerSnapshot<S>>>>> = {
        let inbox = world.resource::<NetInbox<ServerSnapshot<S>>>();
        inbox.handle()
    };
    let snap = ServerSnapshot::new(last_processed, state);
    let inc = NetIncoming {
        from: conn,
        channel: ChannelKind::Unreliable,
        message: snap,
    };
    inbox_handle
        .lock()
        .expect("prediction inbox handle poisoned")
        .push_back(inc);
}

// ---------------------------------------------------------------------------
// Server-side PredictionInputAckSender
// ---------------------------------------------------------------------------

/// Server-side helper plugin: registers `Sender<PredictionInputAck>` and
/// exposes a helper a game system can call to emit acks once per tick.
///
/// This is intentionally minimal: the server-side input-tracking is
/// game-defined (the canonical way is "the input handler set on
/// `ServerInputHandler<I>` records each input's `seq` per
/// `ConnectionId`, then a system per tick emits the highest"). We
/// provide [`emit_prediction_input_ack`] as a convenience that any
/// exclusive system can call once it knows the per-connection
/// `(conn, last_processed_input)` pair.
pub struct ServerPredictionAckPlugin {
    channel: ChannelKind,
}

impl ServerPredictionAckPlugin {
    pub fn new() -> Self {
        Self {
            channel: ChannelKind::Unreliable,
        }
    }

    pub fn channel(mut self, kind: ChannelKind) -> Self {
        self.channel = kind;
        self
    }

    pub fn register_net(self, net: &NetPlugin) -> Self {
        let _ = net.send::<PredictionInputAck>(self.channel);
        self
    }
}

impl Default for ServerPredictionAckPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ServerPredictionAckPlugin {
    fn build(&self, _app: &mut App) {
        // The sender resource is installed by `NetPlugin::send`. The
        // user-facing entry point is `emit_prediction_input_ack`.
    }
}

/// Game-callable helper: emit a `PredictionInputAck` to `conn` with
/// `seq`. Returns `Err` if no `Sender<PredictionInputAck>` is
/// registered (i.e. `ServerPredictionAckPlugin::register_net` was not
/// called).
pub fn emit_prediction_input_ack(
    world: &World,
    conn: ConnectionId,
    seq: InputSeq,
) -> Result<(), crate::core::error::NetError> {
    let sender = match world.get_resource::<crate::core::sender::Sender<PredictionInputAck>>() {
        Some(s) => s.clone(),
        None => return Err(crate::core::error::NetError::NotConnected),
    };
    sender.send(
        conn,
        PredictionInputAck {
            last_processed_input: seq,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prediction_input_ack_type_id_is_stable() {
        let a = PredictionInputAck::type_id();
        let b = PredictionInputAck::type_id();
        assert_eq!(a, b);
    }

    #[test]
    fn latest_processed_input_default_is_empty() {
        let stash = LatestProcessedInput::default();
        assert!(stash.seq.is_none());
    }
}
