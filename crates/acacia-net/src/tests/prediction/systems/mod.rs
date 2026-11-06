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

type SnapshotInboxHandle = Arc<Mutex<VecDeque<NetIncoming<ServerSnapshot<PlayerState>>>>>;

// ---- Test fixture --------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PlayerInput {
    dx: i32,
}

impl NetMessage for PlayerInput {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test::prediction", "PlayerInput")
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
        MessageTypeId::from_path("test::prediction", "PlayerState")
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
fn push_snapshot(handle: &SnapshotInboxHandle, snap: ServerSnapshot<PlayerState>) {
    let mut q = handle.lock().expect("inbox poisoned");
    q.push_back(NetIncoming {
        from: ConnectionId(0),
        channel: crate::core::channel::ChannelKind::Unreliable,
        message: snap,
    });
}

/// Build a fresh `App` with prediction resources hand-installed (no
/// `NetPlugin` -- we control all wire I/O via the inbox handle).
fn make_app(initial: PlayerState) -> (App, SnapshotInboxHandle) {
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
    let inputs_arc = Arc::new(Mutex::new(inputs.to_vec()));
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
    let inputs_arc = Arc::new(Mutex::new(inputs.to_vec()));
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

// ---- Test 6: a reconnect starts from no input ack -----------------

#[cfg(feature = "replication")]
#[test]
fn reconnect_does_not_reuse_the_previous_ack() {
    use crate::core::error::DisconnectReason;
    use crate::core::net::NetEvent;
    use crate::prediction::bridge::{
        LatestProcessedInput, PredictionInputAck, net_drain_prediction_input_ack,
    };

    let server = ConnectionId(1);
    let mut world = acacia_ecs::World::new();
    world.register_event::<NetEvent>();
    let mut config = PredictionConfig::new();
    config.server_conn = Some(server);
    world.insert_resource(config);
    world.insert_resource(InputBuffer::<PlayerInput>::with_capacity(8));
    world.insert_resource(LatestProcessedInput {
        seq: Some(InputSeq(500)),
    });
    let acks = NetInbox::<PredictionInputAck>::new();
    let ack_handle = acks.handle();
    world.insert_resource(acks);

    world.send_event(NetEvent::Disconnected {
        conn: server,
        reason: DisconnectReason::RemoteClose,
    });
    world.swap_events();
    net_predict_handle_disconnect::<PlayerInput>(&mut world);
    assert_eq!(world.resource::<LatestProcessedInput>().seq, None);

    // The next session numbers its inputs from the start, and its
    // server's first ack is taken even though it is below the old one.
    ack_handle
        .lock()
        .expect("ack inbox poisoned")
        .push_back(NetIncoming {
            from: ConnectionId(2),
            channel: crate::core::channel::ChannelKind::Unreliable,
            message: PredictionInputAck {
                last_processed_input: InputSeq(2),
            },
        });
    net_drain_prediction_input_ack(&mut world);
    assert_eq!(
        world.resource::<LatestProcessedInput>().seq,
        Some(InputSeq(2))
    );
}
