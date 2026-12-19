//! The two systems prediction installs:
//!
//! - **`net_predict`** (FixedUpdate set): produce a fresh input via the
//!   user-supplied input producer, append it to the buffer, advance the
//!   predicted state by one fixed step, and send the input to the server.
//!
//! - **`net_reconcile`** (Update set, after `net_drain` in EarlyUpdate):
//!   drain incoming `ServerSnapshot<S>` messages. For each snapshot,
//!   compare the buffered local state at `last_processed_input` to the
//!   server state. On match -- discard buffered inputs up through that
//!   seq. On mismatch -- snap predicted state to server state and
//!   re-apply buffered inputs strictly after that seq.
//!
//! ## Determinism
//!
//! The `apply_input` implementation must be deterministic. Given the same
//! `(state, input, dt)` it must produce bit-identical output. Tests
//! `deterministic_reconciliation_property` and
//! `mismatch_triggers_snap_and_reapply` exercise both branches.

use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use acacia_ecs::{Res, ResMut};

use crate::core::message::NetInbox;
use crate::core::net::ConnectionId;
use crate::core::sender::Sender;
use crate::prediction::buffer::{InputBuffer, InputFrame};
use crate::prediction::predicted::Predicted;
use crate::prediction::seq::InputSeq;
use crate::prediction::snapshot::ServerSnapshot;

// ---------------------------------------------------------------------------
// Predicted-state resource
// ---------------------------------------------------------------------------

/// The single-player predicted-state resource.
///
/// W4 ships a one-entity-per-app model: the local player. W5 (or
/// replication, sibling agent) generalises this to a per-entity component
/// store. The resource shape is intentionally a thin wrapper so the
/// generalisation does not break the API.
pub struct PredictedState<S> {
    /// The predicted state. Mutated by `net_predict`, snapped by
    /// `net_reconcile`.
    pub current: S,
}

impl<S> PredictedState<S> {
    pub fn new(initial: S) -> Self {
        Self { current: initial }
    }
}

impl<S: Send + Sync + 'static> Resource for PredictedState<S> {}

// ---------------------------------------------------------------------------
// Per-frame configuration
// ---------------------------------------------------------------------------

/// Tunables for the prediction loop.
///
/// `server_conn` is the `ConnectionId` of the server we send inputs to.
pub struct PredictionConfig {
    pub server_conn: Option<ConnectionId>,
    pub fixed_dt: f32,
}

impl PredictionConfig {
    pub fn new() -> Self {
        Self {
            server_conn: None,
            fixed_dt: 1.0 / 50.0,
        }
    }
}

impl Default for PredictionConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for PredictionConfig {}

/// Runtime counters for client-side prediction and server-side input drain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PredictionStats {
    pub inputs_produced: u64,
    pub inputs_sent: u64,
    pub input_send_failures: u64,
    pub snapshots_received: u64,
    pub reconciliations: u64,
    pub confirmed_inputs_dropped: u64,
    pub inputs_replayed: u64,
    pub disconnect_clears: u64,
    pub server_inputs_received: u64,
}

impl Resource for PredictionStats {}

// ---------------------------------------------------------------------------
// The user-supplied input producer
// ---------------------------------------------------------------------------

/// Resource holding the user's "what input does the local player want
/// this tick?" callback.
///
/// Stored as an `Arc<Mutex<...>>` so the system can capture it cheaply
/// and the user can swap the producer at runtime (rebinding, replay, ...).
pub struct InputProducer<I>(pub Arc<Mutex<dyn FnMut() -> I + Send + Sync>>);

impl<I> Clone for InputProducer<I> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<I: Send + Sync + 'static> Resource for InputProducer<I> {}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// FixedUpdate system: produce + apply + send the next input.
///
/// Generic over the user's `S: Predicted` state. `S::Input` must implement
/// the `NetMessage` trait so we can send it to the server, but this
/// system doesn't enforce that bound -- the plugin builder does.
pub fn net_predict_system<S>(
    mut state: ResMut<PredictedState<S>>,
    mut buffer: ResMut<InputBuffer<S::Input>>,
    config: Res<PredictionConfig>,
    producer: Res<InputProducer<S::Input>>,
    sender: Option<Res<Sender<InputEnvelope<S::Input>>>>,
    mut stats: Option<ResMut<PredictionStats>>,
) where
    S: Predicted,
    S::Input: Clone,
    InputEnvelope<S::Input>: crate::core::message::NetMessage,
{
    // 1) Produce the input for this fixed tick.
    let input: S::Input = {
        let mut p = producer.0.lock().expect("InputProducer mutex poisoned");
        (p)()
    };
    if let Some(stats) = stats.as_mut() {
        stats.inputs_produced += 1;
    }

    // 2) Reserve a seq, buffer the frame, advance local state.
    let seq = buffer.next_seq();
    buffer.push(InputFrame {
        seq,
        input: input.clone(),
    });
    S::apply_input(&mut state.current, &input, config.fixed_dt);

    // 3) Send to server (no-op if we have no server connection or no
    // sender registered yet).
    if let (Some(conn), Some(sender)) = (config.server_conn, sender) {
        let envelope = InputEnvelope { seq, input };
        // Send failure is logged but not fatal; the buffered input is
        // still in the local buffer, so subsequent ticks resend nothing
        // (we don't retry individual frames -- reliable ordering is the
        // channel's job, not ours).
        if let Err(e) = sender.send(conn, envelope) {
            if let Some(stats) = stats.as_mut() {
                stats.input_send_failures += 1;
            }
            tracing::warn!(
                target: "acacia_net::prediction",
                "input send failed: {e}"
            );
        } else if let Some(stats) = stats.as_mut() {
            stats.inputs_sent += 1;
        }
    }
}

/// Update system: drain server snapshots and reconcile.
///
/// Runs after `net_drain` (EarlyUpdate) so the inbox is populated.
pub fn net_reconcile_system<S>(
    snapshots: Option<Res<NetInbox<ServerSnapshot<S>>>>,
    mut state: ResMut<PredictedState<S>>,
    mut buffer: ResMut<InputBuffer<S::Input>>,
    config: Res<PredictionConfig>,
    mut stats: Option<ResMut<PredictionStats>>,
) where
    S: Predicted + crate::core::message::NetMessage,
{
    let Some(snapshots) = snapshots else {
        return;
    };
    let drained = snapshots.drain();
    if let Some(stats) = stats.as_mut() {
        stats.snapshots_received += drained.len() as u64;
    }
    let Some(latest) = drained.into_iter().max_by(|a, b| {
        a.message
            .last_processed_input
            .cmp_wrapping(b.message.last_processed_input)
    }) else {
        // No snapshot this tick -- nothing to do.
        return;
    };

    let snap_seq = latest.message.last_processed_input;
    let server_state = latest.message.state.clone();

    // Drop confirmed inputs (<= snap_seq).
    let before_drop = buffer.len();
    buffer.drop_up_to(snap_seq);
    let after_drop = buffer.len();
    let replay_count = buffer.iter_after(snap_seq).count() as u64;
    if let Some(stats) = stats.as_mut() {
        stats.reconciliations += 1;
        stats.confirmed_inputs_dropped += before_drop.saturating_sub(after_drop) as u64;
        stats.inputs_replayed += replay_count;
    }

    // Compute what our predicted state *would* be at the snapshot seq.
    // Strategy: roll our predicted state back to the server state, then
    // re-apply every buffered input strictly after `snap_seq`. If the
    // server's view matches what we would have computed, this is a
    // no-op snap (we replace the predicted state with the server's
    // state and re-apply on top -- bit-identical outcome on a match).
    //
    // Rationale: we cannot cheaply maintain "predicted state at seq N"
    // history without snapshotting on every fixed step; the per-tick
    // re-application from the server's confirmed point is the standard
    // approach (see Quake 3 / Source / Overwatch GDC talks) and is
    // O(unconfirmed_inputs) per snapshot.
    let predicted_before_snap = state.current.clone();

    state.current = server_state.clone();
    for frame in buffer.iter_after(snap_seq) {
        S::apply_input(&mut state.current, &frame.input, config.fixed_dt);
    }

    if state.current != predicted_before_snap {
        tracing::debug!(
            target: "acacia_net::prediction",
            "reconciliation snapped predicted state at seq {:?}",
            snap_seq
        );
    }
}

// ---------------------------------------------------------------------------
// InputEnvelope wire type
// ---------------------------------------------------------------------------

/// Wire envelope wrapping a `(seq, input)` pair.
///
/// The user's `T_input` is the inner payload; we tag it with `seq` so the
/// server can echo `last_processed_input` back. `InputEnvelope<I>`
/// implements `NetMessage` via the same generic trick `ServerSnapshot`
/// uses (`MessageTypeId` derived from outer-path + `<I>` suffix).
#[derive(Debug, Clone)]
pub struct InputEnvelope<I> {
    pub seq: InputSeq,
    pub input: I,
}

impl<I: crate::core::wire::NetWire> crate::core::wire::NetWire for InputEnvelope<I> {
    fn encode(
        &self,
        w: &mut crate::core::net_serializable::NetWriter<'_>,
    ) -> Result<(), crate::core::net_serializable::NetCodecError> {
        self.seq.encode(w)?;
        self.input.encode(w)
    }
    fn decode(
        r: &mut crate::core::net_serializable::NetReader<'_>,
    ) -> Result<Self, crate::core::net_serializable::NetCodecError> {
        Ok(Self {
            seq: InputSeq::decode(r)?,
            input: I::decode(r)?,
        })
    }
}

impl<I> crate::core::message::NetMessage for InputEnvelope<I>
where
    I: crate::core::message::NetMessage + Clone,
{
    fn type_id() -> crate::core::message::MessageTypeId {
        let module = "acacia_net::prediction::systems";
        let leaf = "InputEnvelope";
        let inner = I::type_name();
        let composed = format!("{leaf}<{inner}>");
        crate::core::message::MessageTypeId::from_path(module, &composed)
    }
    fn type_name() -> &'static str {
        "InputEnvelope"
    }
}

// ---------------------------------------------------------------------------
// Server-side input receiver (W4.5 B5)
// ---------------------------------------------------------------------------

type ServerInputCallback<I> = dyn FnMut(ConnectionId, &I) + Send + Sync;

/// Pluggable handler invoked once per drained `InputEnvelope<I>` on the
/// server. Game code stores its own handler as a resource and the
/// `net_input_recv` system calls it for every input that arrives.
///
/// The default handler is a no-op (just observes the arrival). Replace it
/// with a closure that applies the input into the authoritative
/// simulation, optionally consulting `ValidatorRegistry` for clamping.
pub struct ServerInputHandler<I> {
    handler: Arc<Mutex<ServerInputCallback<I>>>,
}

impl<I> ServerInputHandler<I> {
    /// Construct with a custom handler. Pass an `FnMut` that the system
    /// invokes once per input.
    pub fn new<F>(handler: F) -> Self
    where
        F: FnMut(crate::core::net::ConnectionId, &I) + Send + Sync + 'static,
    {
        Self {
            handler: Arc::new(Mutex::new(handler)),
        }
    }
}

impl<I> Default for ServerInputHandler<I>
where
    I: Send + Sync + 'static,
{
    fn default() -> Self {
        Self::new(|_, _| {})
    }
}

impl<I> Clone for ServerInputHandler<I> {
    fn clone(&self) -> Self {
        Self {
            handler: self.handler.clone(),
        }
    }
}

impl<I: Send + Sync + 'static> Resource for ServerInputHandler<I> {}

/// W8.5 fix A9: client-side disconnect handler for the prediction module.
///
/// When the server connection drops we (a) drop any unacked inputs from the
/// local `InputBuffer` so reconciliation does not re-send stale predictions
/// after reconnect, (b) forget the server's input ack, which numbers the
/// lost session's inputs while the new session numbers its own from the
/// start, and (c) clear `PredictionConfig.server_conn` so subsequent
/// `net_predict_system` calls become local-only until a fresh connection
/// installs a new server id.
///
/// Generic over `I: NetMessage + Clone` so it matches the buffer type the
/// `PredictionPlugin<S>` installs.
pub fn net_predict_handle_disconnect<I>(world: &mut acacia_ecs::World)
where
    I: Send + Sync + 'static,
{
    let lost_server: bool = {
        let server_conn = world.get_resource::<PredictionConfig>().and_then(|c| c.server_conn);
        let Some(server_conn) = server_conn else {
            return;
        };
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events
                .iter()
                .any(|ev| matches!(ev, crate::core::net::NetEvent::Disconnected { conn, .. } if *conn == server_conn)),
            None => false,
        }
    };
    if !lost_server {
        return;
    }
    // Clear the in-flight input buffer so reconnect starts clean.
    if let Some(buf) = world.get_resource_mut::<InputBuffer<I>>() {
        // No public `clear`, so reconstruct in place.
        let cap = buf.capacity();
        *buf = InputBuffer::<I>::with_capacity(cap);
    }
    #[cfg(feature = "replication")]
    if let Some(ack) = world.get_resource_mut::<super::bridge::LatestProcessedInput>() {
        ack.seq = None;
    }
    if let Some(cfg) = world.get_resource_mut::<PredictionConfig>() {
        cfg.server_conn = None;
    }
    if let Some(stats) = world.get_resource_mut::<PredictionStats>() {
        stats.disconnect_clears += 1;
    }
}

/// Drain the per-tick `NetInbox<InputEnvelope<I>>` on the server. Each
/// drained envelope is dispatched to the registered
/// [`ServerInputHandler<I>`] (a no-op by default).
///
/// Installed by [`super::plugin::ServerPredictionPlugin`] in `EarlyUpdate`,
/// so the inbox has already been filled by `net_drain`.
pub fn net_input_recv<I>(world: &mut acacia_ecs::World)
where
    I: crate::core::message::NetMessage + Clone,
{
    let inbox_present = world
        .get_resource::<crate::core::message::NetInbox<InputEnvelope<I>>>()
        .is_some();
    if !inbox_present {
        return;
    }
    let incoming = world
        .resource::<crate::core::message::NetInbox<InputEnvelope<I>>>()
        .drain();
    if incoming.is_empty() {
        return;
    }
    if let Some(stats) = world.get_resource_mut::<PredictionStats>() {
        stats.server_inputs_received += incoming.len() as u64;
    }
    // Insert a default handler resource if the user did not provide one,
    // so unconfigured servers don't silently drop inputs without a hook.
    if world.get_resource::<ServerInputHandler<I>>().is_none() {
        world.insert_resource(ServerInputHandler::<I>::default());
    }
    // Take the handler Arc out so we can drop the world borrow while
    // calling user code that might want world access.
    let handler = world.resource::<ServerInputHandler<I>>().handler.clone();
    let mut handler = handler.lock().expect("ServerInputHandler poisoned");
    for inc in incoming {
        (handler)(inc.from, &inc.message.input);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/prediction/systems/mod.rs"]
mod tests;
