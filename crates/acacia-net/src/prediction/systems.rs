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
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InputEnvelope<I> {
    pub seq: InputSeq,
    pub input: I,
}

impl<I> crate::core::message::NetMessage for InputEnvelope<I>
where
    I: crate::core::message::NetMessage
        + Clone
        + Send
        + Sync
        + 'static
        + serde::Serialize
        + for<'de> serde::Deserialize<'de>,
{
    fn type_id() -> crate::core::message::MessageTypeId {
        let module = "acacia_net::prediction::systems";
        let leaf = "InputEnvelope";
        let inner = I::type_name();
        let composed = format!("{leaf}<{inner}>");
        crate::core::message::MessageTypeId::from_path(module, &composed, 0)
    }
    fn type_name() -> &'static str {
        "InputEnvelope"
    }
}

// ---------------------------------------------------------------------------
// Server-side input receiver (W4.5 B5)
// ---------------------------------------------------------------------------

/// Pluggable handler invoked once per drained `InputEnvelope<I>` on the
/// server. Game code stores its own handler as a resource and the
/// `net_input_recv` system calls it for every input that arrives.
///
/// The default handler is a no-op (just observes the arrival). Replace it
/// with a closure that applies the input into the authoritative
/// simulation, optionally consulting `ValidatorRegistry` for clamping.
pub struct ServerInputHandler<I> {
    handler: Arc<Mutex<dyn FnMut(crate::core::net::ConnectionId, &I) + Send + Sync>>,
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
/// after reconnect, and (b) clear `PredictionConfig.server_conn` so
/// subsequent `net_predict_system` calls become local-only until a fresh
/// connection installs a new server id.
///
/// Generic over `I: NetMessage + Clone` so it matches the buffer type the
/// `PredictionPlugin<S>` installs.
pub fn net_predict_handle_disconnect<I>(world: &mut acacia_ecs::World)
where
    I: Send + Sync + 'static,
{
    let lost_server: bool = {
        let server_conn = world
            .get_resource::<PredictionConfig>()
            .and_then(|c| c.server_conn);
        let Some(server_conn) = server_conn else {
            return;
        };
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events.iter().any(|ev| {
                matches!(ev, crate::core::net::NetEvent::Disconnected { conn, .. } if *conn == server_conn)
            }),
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
mod tests {
    //! These tests exercise the prediction systems directly without a
    //! transport. They drive the systems by injecting frames into a
    //! manually-constructed `NetInbox<ServerSnapshot<S>>` via the
    //! crate-private `handle()` constructor.
    //!
    //! Three properties are verified:
    //!
    //! 1. **Deterministic reconciliation**: given identical inputs, re-applying
    //!    from server state at seq N yields the same predicted state as
    //!    the original forward simulation through seq N+k.
    //! 2. **Mismatch reconciliation**: a snapshot with a different server state
    //!    snaps the predicted state and re-applies buffered inputs > N.
    //! 3. **Empty buffer**: a snapshot arriving with no buffered inputs
    //!    does not panic and snaps state to the server's view.

    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use acacia_app::App;
    use acacia_ecs::Phase;
    use serde::{Deserialize, Serialize};

    use super::*;
    use crate::core::message::{MessageTypeId, NetInbox, NetIncoming, NetMessage};
    use crate::core::net::ConnectionId;
    use crate::prediction::buffer::InputBuffer;
    use crate::prediction::predicted::Predicted;

    // ---- Test fixture --------------------------------------------------

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct PlayerInput {
        dx: i32,
    }

    impl NetMessage for PlayerInput {
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("test::prediction", "PlayerInput", 0)
        }
        fn type_name() -> &'static str {
            "PlayerInput"
        }
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct PlayerState {
        x: i32,
    }

    impl NetMessage for PlayerState {
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("test::prediction", "PlayerState", 0)
        }
        fn type_name() -> &'static str {
            "PlayerState"
        }
    }

    impl Predicted for PlayerState {
        type Input = PlayerInput;
        fn apply_input(state: &mut Self, input: &Self::Input, _dt: f32) {
            state.x = state.x.wrapping_add(input.dx);
        }
    }

    /// Push a synthetic incoming snapshot into the supplied inbox handle.
    /// Mirrors what the runtime's decoder closure does on real receive.
    fn push_snapshot(
        handle: &Arc<Mutex<VecDeque<NetIncoming<ServerSnapshot<PlayerState>>>>>,
        snap: ServerSnapshot<PlayerState>,
    ) {
        let mut q = handle.lock().expect("inbox poisoned");
        q.push_back(NetIncoming {
            from: ConnectionId(0),
            channel: crate::core::channel::ChannelKind::Unreliable,
            message: snap,
        });
    }

    /// Build a fresh `App` with prediction resources hand-installed (no
    /// `NetPlugin` -- we control all wire I/O via the inbox handle).
    fn make_app(
        initial: PlayerState,
    ) -> (
        App,
        Arc<Mutex<VecDeque<NetIncoming<ServerSnapshot<PlayerState>>>>>,
    ) {
        let mut app = App::new();
        app.add_resource(PredictedState::<PlayerState>::new(initial));
        app.add_resource(InputBuffer::<PlayerInput>::with_capacity(64));
        app.add_resource(PredictionStats::default());
        let mut config = PredictionConfig::new();
        config.fixed_dt = 1.0 / 50.0;
        app.add_resource(config);

        // Default producer (overridable per-test).
        let producer: InputProducer<PlayerInput> =
            InputProducer(Arc::new(Mutex::new(|| PlayerInput { dx: 0 })));
        app.add_resource(producer);

        // Inbox: install a `NetInbox<ServerSnapshot<PlayerState>>` so the
        // system finds the resource. Grab its handle to inject snapshots.
        let inbox = NetInbox::<ServerSnapshot<PlayerState>>::new();
        let handle = inbox.handle();
        app.add_resource(inbox);

        // Systems.
        app.schedule
            .add_system(Phase::FixedUpdate, net_predict_system::<PlayerState>);
        app.schedule
            .add_system(Phase::Update, net_reconcile_system::<PlayerState>);

        // Need a FixedTimestep so FixedUpdate runs every frame.
        let mut fs = acacia_ecs::FixedTimestep::new();
        fs.fixed_delta_secs = 1.0 / 50.0;
        fs.delta_secs = 1.0 / 50.0;
        app.world.insert_resource(fs);

        (app, handle)
    }

    fn set_producer<F>(app: &mut App, f: F)
    where
        F: FnMut() -> PlayerInput + Send + Sync + 'static,
    {
        app.world
            .insert_resource(InputProducer::<PlayerInput>(Arc::new(Mutex::new(f))));
    }

    fn step_frame_with_dt(app: &mut App, dt: f32) {
        app.world
            .resource_mut::<acacia_ecs::FixedTimestep>()
            .delta_secs = dt;
        app.update();
    }

    // ---- Test 1: deterministic reconciliation -------------------------

    #[test]
    fn deterministic_reconciliation_property() {
        // Forward-simulate 10 ticks with a known input sequence.
        let inputs = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

        // Compute ground truth at each tick by hand.
        let mut x = 0i32;
        let mut history = vec![0i32];
        for inp in inputs.iter() {
            x = x.wrapping_add(*inp);
            history.push(x);
        }
        // history[i] = state after consuming inputs[0..i].

        // Build app, run 10 forward ticks. The producer feeds inputs in
        // order and returns `0` once exhausted (so reconcile-time
        // FixedUpdate steps -- delta=0 -- don't panic; we skip them via
        // delta=0 anyway).
        let (mut app, handle) = make_app(PlayerState { x: 0 });
        let inputs_arc = Arc::new(Mutex::new(inputs.iter().copied().collect::<Vec<_>>()));
        let inputs_arc_cloned = inputs_arc.clone();
        set_producer(&mut app, move || {
            let mut v = inputs_arc_cloned.lock().expect("inputs lock");
            PlayerInput {
                dx: if v.is_empty() { 0 } else { v.remove(0) },
            }
        });

        // Step exactly 10 fixed ticks: each `update()` with delta ==
        // fixed_dt advances the FixedUpdate accumulator by one step.
        for _ in 0..10 {
            step_frame_with_dt(&mut app, 1.0 / 50.0);
        }
        let predicted_after_10 = app
            .world
            .resource::<PredictedState<PlayerState>>()
            .current
            .clone();
        assert_eq!(
            predicted_after_10.x, history[10],
            "forward sim must produce ground truth"
        );

        // The buffer holds all 10 inputs (none confirmed). Inject a
        // snapshot saying the server has processed seq 4 (i.e. the first
        // 5 inputs) and is at the corresponding ground-truth x.
        let snap_seq = InputSeq(4);
        let server_state = PlayerState { x: history[5] }; // after inputs[0..=4]
        push_snapshot(&handle, ServerSnapshot::new(snap_seq, server_state.clone()));

        // Run one more update to let reconcile fire. Producer should not
        // produce another input (queue empty -> dx=0), so we step with
        // delta = 0 to skip FixedUpdate but still run Update.
        step_frame_with_dt(&mut app, 0.0);

        // After reconcile, buffer should hold inputs with seq > 4
        // (5..=9) and the predicted state should equal ground truth at
        // tick 10 (because server state at seq 4 + replay of inputs[5..=9]
        // == ground truth at tick 10).
        let post_reconcile = app
            .world
            .resource::<PredictedState<PlayerState>>()
            .current
            .clone();
        assert_eq!(
            post_reconcile, predicted_after_10,
            "match-path reconcile must be bit-identical to forward sim"
        );
        // Buffer drops <=4, keeps 5..=9: 5 frames.
        assert_eq!(
            app.world.resource::<InputBuffer<PlayerInput>>().len(),
            5,
            "confirmed inputs should be dropped"
        );
        let stats = app.world.resource::<PredictionStats>();
        assert_eq!(stats.inputs_produced, 10);
        assert_eq!(stats.snapshots_received, 1);
        assert_eq!(stats.reconciliations, 1);
        assert_eq!(stats.confirmed_inputs_dropped, 5);
        assert_eq!(stats.inputs_replayed, 5);
    }

    // ---- Test 2: mismatch reconciliation ------------------------------

    #[test]
    fn mismatch_triggers_snap_and_reapply() {
        // Forward sim 6 inputs: dx = [10, 10, 10, 10, 10, 10] -> x = 60.
        let inputs = [10i32; 6];
        let (mut app, handle) = make_app(PlayerState { x: 0 });
        let inputs_arc = Arc::new(Mutex::new(inputs.iter().copied().collect::<Vec<_>>()));
        let inputs_arc_cloned = inputs_arc.clone();
        set_producer(&mut app, move || {
            let mut v = inputs_arc_cloned.lock().expect("inputs lock");
            PlayerInput {
                dx: if v.is_empty() { 0 } else { v.remove(0) },
            }
        });

        for _ in 0..6 {
            step_frame_with_dt(&mut app, 1.0 / 50.0);
        }
        // Local predicted x = 60.
        assert_eq!(
            app.world
                .resource::<PredictedState<PlayerState>>()
                .current
                .x,
            60
        );

        // Server claims that at seq 2 (3rd input processed) the
        // authoritative state is x = -100 (not 30 as we computed). After
        // reconcile, we should:
        //   1. Snap to x = -100.
        //   2. Re-apply inputs with seq > 2 (3 more 10s) -> x = -70.
        push_snapshot(
            &handle,
            ServerSnapshot::new(InputSeq(2), PlayerState { x: -100 }),
        );
        step_frame_with_dt(&mut app, 0.0);

        let post = app
            .world
            .resource::<PredictedState<PlayerState>>()
            .current
            .clone();
        assert_eq!(
            post.x, -70,
            "mismatch must snap to server state and re-apply unconfirmed inputs"
        );
        // Buffer: dropped 0,1,2; keeps 3,4,5 -> 3 frames.
        assert_eq!(app.world.resource::<InputBuffer<PlayerInput>>().len(), 3);
    }

    // ---- Test 3: empty buffer does not panic --------------------------

    #[test]
    fn empty_buffer_snapshot_does_not_panic() {
        let (mut app, handle) = make_app(PlayerState { x: 5 });
        set_producer(&mut app, || PlayerInput { dx: 0 });
        // Step zero fixed ticks; buffer is empty.
        // Inject a snapshot referencing some arbitrary (unreached) seq.
        push_snapshot(
            &handle,
            ServerSnapshot::new(InputSeq(42), PlayerState { x: 999 }),
        );
        // No panic; reconcile snaps to server state.
        step_frame_with_dt(&mut app, 0.0);
        assert_eq!(
            app.world
                .resource::<PredictedState<PlayerState>>()
                .current
                .x,
            999,
            "empty-buffer snapshot must still snap state"
        );
        // Buffer remains empty.
        assert!(app.world.resource::<InputBuffer<PlayerInput>>().is_empty());
    }

    // ---- Test 4: sequence wraparound ----------------------------------

    #[test]
    fn sequence_wraparound_inputs_are_handled() {
        // Construct a buffer whose `next` is u32::MAX - 1, so the inputs
        // we produce span u32::MAX - 1, u32::MAX, 0, 1. The reconcile
        // path must compare them correctly across the wrap.
        let (mut app, handle) = make_app(PlayerState { x: 0 });
        // Advancing the buffer's `next` to u32::MAX - 1 through
        // `next_seq()` would require ~4 billion iterations, which is
        // impractical in a unit test. Instead, exercise the
        // wraparound-sensitive parts of the API (buffer `iter_after` /
        // `drop_up_to`) directly with hand-built seqs, then exercise the
        // reconcile system with a snapshot whose `last_processed_input`
        // is u32::MAX (which the seq comparator handles via
        // `cmp_wrapping`).
        let mut buf = InputBuffer::<PlayerInput>::with_capacity(8);
        // Force buffer's next to u32::MAX - 1 by pushing pre-built frames
        // (this exercises the same `at_or_after` / `iter_after` machinery
        // the reconcile path uses).
        let seqs = [
            InputSeq(u32::MAX - 1),
            InputSeq(u32::MAX),
            InputSeq(0),
            InputSeq(1),
        ];
        for s in seqs.iter() {
            // We bypass `next_seq` and push directly. To keep
            // monotonicity assertions in push() happy, we don't go
            // through push -- use a fresh buffer per test of the API.
            // The buffer's debug_assert allows pushing if the new seq is
            // strictly after the last; our sequence is monotonic under
            // wraparound semantics, so push() is fine.
            buf.push(super::InputFrame {
                seq: *s,
                input: PlayerInput { dx: 1 },
            });
        }
        assert_eq!(buf.len(), 4);
        // drop_up_to(u32::MAX) drops the first two; iter_after(u32::MAX)
        // returns the wrapped-around 0 and 1.
        let after: Vec<u32> = buf
            .iter_after(InputSeq(u32::MAX))
            .map(|f| f.seq.raw())
            .collect();
        assert_eq!(after, vec![0u32, 1u32]);
        buf.drop_up_to(InputSeq(u32::MAX));
        let remaining: Vec<u32> = buf.iter().map(|f| f.seq.raw()).collect();
        assert_eq!(remaining, vec![0u32, 1u32]);

        // And via the actual system path, push a snapshot whose
        // last_processed_input wraps. We can't easily get the buffer's
        // `next` to u32::MAX, but the reconcile system's seq math is the
        // same code path the unit test above exercises -- this asserts
        // the integration didn't accidentally call non-wraparound-safe
        // comparators.
        push_snapshot(
            &handle,
            ServerSnapshot::new(InputSeq(u32::MAX), PlayerState { x: 7 }),
        );
        step_frame_with_dt(&mut app, 0.0);
        assert_eq!(
            app.world
                .resource::<PredictedState<PlayerState>>()
                .current
                .x,
            7
        );
    }

    // ---- Test 5: input envelope wire id is stable ---------------------

    #[test]
    fn input_envelope_message_type_id_is_stable_and_unique() {
        let a = <InputEnvelope<PlayerInput> as NetMessage>::type_id();
        let b = <InputEnvelope<PlayerInput> as NetMessage>::type_id();
        assert_eq!(a, b);

        // Different inner type -> different id.
        let other = <InputEnvelope<PlayerState> as NetMessage>::type_id();
        assert_ne!(a, other);
    }
}
