//! `PredictionPlugin<S>` -- registers the prediction systems and resources.
//!
//! Generic over `S: Predicted + NetMessage`. The user constructs the
//! plugin with an initial predicted state, an input producer closure,
//! and (optionally) the server connection id. The plugin:
//!
//! 1. Inserts `PredictedState<S>`, `InputBuffer<S::Input>`,
//!    `PredictionConfig`, and `InputProducer<S::Input>` as resources.
//! 2. Registers the wire types `InputEnvelope<S::Input>` (outbound) and
//!    `ServerSnapshot<S>` (inbound) with the supplied `NetPlugin`.
//! 3. Installs `net_predict_system::<S>` in `FixedUpdate` under the
//!    `"net_predict"` set.
//! 4. Installs `net_reconcile_system::<S>` in `Update` under the
//!    `"net_reconcile"` set, ordered after `"net_drain"`.
//!
//! Channel selection: inputs ride `ReliableOrdered` (server must process
//! every input in order); snapshots ride `Unreliable` (the server sends
//! one snapshot per tick; an older one missed is not worth waiting for).
//! Both are spec-mandated defaults the user can override via the builder.

use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::core::channel::ChannelKind;
use crate::core::message::NetMessage;
use crate::core::net::ConnectionId;
use crate::core::plugin::NetPlugin;
use crate::prediction::buffer::InputBuffer;
use crate::prediction::predicted::Predicted;
use crate::prediction::rollback::PredictedEntity;
use crate::prediction::systems::{
    net_predict_handle_disconnect, net_predict_system, net_reconcile_system, InputEnvelope,
    InputProducer, PredictedState, PredictionConfig,
};

/// Spec-compliant prediction plugin.
///
/// Wire registration is delegated to a borrowed `&NetPlugin` so the
/// caller controls transport selection and other top-level concerns.
/// `build` is split into two steps: `register_net(&NetPlugin)` declares
/// the wire types with the net plugin (call BEFORE
/// `app.add_plugin(net_plugin)`), and `build(&mut App)` installs the
/// engine-side resources and systems (call AFTER the net plugin has
/// built so `Sender<InputEnvelope<I>>` exists as a resource).
pub struct PredictionPlugin<S: Predicted + NetMessage>
where
    S::Input: NetMessage + Clone,
{
    initial_state: Mutex<Option<S>>,
    entity: PredictedEntity,
    producer: Arc<Mutex<dyn FnMut() -> S::Input + Send + Sync>>,
    server_conn: Option<ConnectionId>,
    fixed_dt: f32,
    buffer_capacity: usize,
    rollback_radius_m: f32,
    input_channel: ChannelKind,
    snapshot_channel: ChannelKind,
}

impl<S: Predicted + NetMessage> PredictionPlugin<S>
where
    S::Input: NetMessage + Clone,
{
    /// Construct with the initial predicted state and an input producer.
    pub fn new<F>(initial_state: S, entity: PredictedEntity, producer: F) -> Self
    where
        F: FnMut() -> S::Input + Send + Sync + 'static,
    {
        Self {
            initial_state: Mutex::new(Some(initial_state)),
            entity,
            producer: Arc::new(Mutex::new(producer)),
            server_conn: None,
            fixed_dt: 1.0 / 50.0,
            buffer_capacity: InputBuffer::<S::Input>::DEFAULT_CAPACITY,
            rollback_radius_m: 5.0,
            input_channel: ChannelKind::ReliableOrdered,
            snapshot_channel: ChannelKind::Unreliable,
        }
    }

    /// Set the server `ConnectionId`. May be set later via
    /// `ResMut<PredictionConfig>::server_conn` once the connection
    /// completes.
    pub fn with_server(mut self, conn: ConnectionId) -> Self {
        self.server_conn = Some(conn);
        self
    }

    /// Fixed timestep in seconds. Default `1.0 / 50.0`.
    pub fn fixed_dt(mut self, dt: f32) -> Self {
        self.fixed_dt = dt;
        self
    }

    /// Override the input ring buffer's capacity.
    pub fn buffer_capacity(mut self, n: usize) -> Self {
        self.buffer_capacity = n;
        self
    }

    /// Pin radius for `with_pinned_neighbors`. Default 5.0 metres.
    pub fn rollback_radius_m(mut self, r: f32) -> Self {
        self.rollback_radius_m = r;
        self
    }

    /// Override the channel inputs ride on. Default `ReliableOrdered`.
    pub fn input_channel(mut self, kind: ChannelKind) -> Self {
        self.input_channel = kind;
        self
    }

    /// Override the channel snapshots ride on. Default `Unreliable`.
    pub fn snapshot_channel(mut self, kind: ChannelKind) -> Self {
        self.snapshot_channel = kind;
        self
    }

    /// Declare the wire types with the network plugin.
    ///
    /// Call this BEFORE `app.add_plugin(net_plugin)`. The returned plugin
    /// is then ready to be added to the `App` after `net_plugin` builds.
    pub fn register_net(self, net: &NetPlugin) -> Self {
        // Outbound: InputEnvelope<S::Input>
        let _sender = net.send::<InputEnvelope<S::Input>>(self.input_channel);
        // Inbound: ServerSnapshot<S>
        net.recv::<crate::prediction::snapshot::ServerSnapshot<S>>(self.snapshot_channel);
        self
    }
}

impl<S: Predicted + NetMessage> Plugin for PredictionPlugin<S>
where
    S::Input: NetMessage + Clone,
{
    fn build(&self, app: &mut App) {
        let initial = self
            .initial_state
            .lock()
            .expect("PredictionPlugin state poisoned")
            .take()
            .expect("PredictionPlugin::build called twice");

        // Resources.
        app.add_resource(PredictedState::<S>::new(initial, self.entity));
        app.add_resource(InputBuffer::<S::Input>::with_capacity(self.buffer_capacity));
        let mut config = PredictionConfig::new();
        config.server_conn = self.server_conn;
        config.rollback_radius_m = self.rollback_radius_m;
        config.fixed_dt = self.fixed_dt;
        app.add_resource(config);
        app.add_resource(InputProducer::<S::Input>(self.producer.clone()));

        // Systems.
        // FixedUpdate: prediction. Set name "net_predict".
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "net_predict", net_predict_system::<S>);

        // Update: reconciliation. Set name "net_reconcile". The
        // `net_drain` set lives in EarlyUpdate which always runs before
        // Update, so no explicit configure_set_order is required across
        // phases. We still declare the named set so callers can order
        // other Update systems relative to reconciliation.
        app.schedule
            .add_system_to_set(Phase::Update, "net_reconcile", net_reconcile_system::<S>);

        // W8.5 fix A9: EarlyUpdate disconnect handler (runs after
        // net_drain, which is where NetEvent is emitted). Clears the
        // InputBuffer and PredictionConfig.server_conn on disconnect so
        // reconnect starts fresh.
        app.add_exclusive_system(
            Phase::EarlyUpdate,
            net_predict_handle_disconnect::<S::Input>,
        );
    }
}

// ---------------------------------------------------------------------------
// Server-side input receiver (W4.5 B5)
// ---------------------------------------------------------------------------

/// Server-side companion to [`PredictionPlugin`]. Registers
/// `NetInbox<InputEnvelope<I>>` on the underlying `NetPlugin` (so the
/// runtime decodes incoming inputs into a per-type inbox) and installs a
/// drain system that hands each input to a user-supplied handler.
///
/// W4.5 ships the drain + handler protocol; full input-side validation is
/// game-defined. The default handler is a no-op that simply observes the
/// input arrived. Callers should register their own handler (e.g. to
/// apply the input into the authoritative simulation, gated by the
/// authority validators).
///
/// This is only useful when the `authority` feature is also enabled —
/// without authority, there is no validation pipeline to feed. The
/// integration test in `tests/prediction.rs` (or any custom server
/// fixture) is the canonical consumer.
pub struct ServerPredictionPlugin<I>
where
    I: NetMessage + Clone,
{
    input_channel: ChannelKind,
    _marker: std::marker::PhantomData<fn(I)>,
}

impl<I> ServerPredictionPlugin<I>
where
    I: NetMessage + Clone,
{
    /// Construct a server-side input receiver plugin. Default channel:
    /// `ReliableOrdered` (matches `PredictionPlugin::input_channel`).
    pub fn new() -> Self {
        Self {
            input_channel: ChannelKind::ReliableOrdered,
            _marker: std::marker::PhantomData,
        }
    }

    /// Override the channel inputs ride on. Must match the client.
    pub fn input_channel(mut self, kind: ChannelKind) -> Self {
        self.input_channel = kind;
        self
    }

    /// Register the inbound side with the net plugin. Call BEFORE
    /// `app.add_plugin(net_plugin)`.
    pub fn register_net(self, net: &NetPlugin) -> Self {
        net.recv::<crate::prediction::systems::InputEnvelope<I>>(self.input_channel);
        self
    }
}

impl<I> Default for ServerPredictionPlugin<I>
where
    I: NetMessage + Clone,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<I> Plugin for ServerPredictionPlugin<I>
where
    I: NetMessage + Clone,
{
    fn build(&self, app: &mut App) {
        // Install a drain system in EarlyUpdate (after net_drain, so the
        // inbox is populated). The drain is a no-op when no handler is
        // registered; users wire `ServerInputHandler<I>` to consume them.
        app.add_exclusive_system(
            Phase::EarlyUpdate,
            crate::prediction::systems::net_input_recv::<I>,
        );
    }
}
