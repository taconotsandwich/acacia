#[cfg(feature = "ui")]
pub(crate) use crate::stream::shutdown_workload::gated_stream_for_clip;
use crate::stream::shutdown_workload::{
    BlockingDecoder, Gate, blocking_stream, blocking_stream_over, enter_blocked_decode,
    wait_until_dropped, witnessed_stream,
};

/// Dropping an interruptible worker wakes its blocked decode.
#[test]
fn dropping_an_interruptible_stream_releases_its_blocked_worker() {
    crate::stream::shutdown_workload::interruptible(false);
}

#[test]
fn shutdown_discards_a_seek_queued_behind_the_interrupted_decode() {
    let budget = budget();
    let gate = Arc::new(Gate::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicBool::new(false));
    let decoder = BlockingDecoder {
        gate: Arc::clone(&gate),
        dropped: Arc::clone(&dropped),
        interruptible: true,
        failure_count: Some(Arc::clone(&calls)),
        frame_after_release: None,
        returned_frame: Arc::new(AtomicBool::new(false)),
        live_at_drop: None,
        drop_gate: None,
    };
    let mut stream = stream_over_decoder(clip(), &budget, Box::new(decoder));
    enter_blocked_decode(&mut stream, &gate);
    stream
        .seek_frame(0.02)
        .expect("queue seek behind blocked decode");
    assert!(
        stream.pending_request.is_none(),
        "seek must reach worker queue"
    );

    drop(stream);
    wait_until_dropped(&dropped);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "shutdown started a queued decode"
    );
    wait_for_budget(&budget);
    assert_eq!(budget.live_decoders(), 0);
}

#[test]
fn dropping_a_scene_retires_all_workers_before_waiting_for_any_decoder() {
    let budget = budget();
    let mut streams = Vec::new();
    let mut gates = Vec::new();
    for _ in 0..4 {
        let (mut stream, gate, _, _) = blocking_stream_over(clip(), &budget, false, None, None);
        enter_blocked_decode(&mut stream, &gate);
        streams.push(stream);
        gates.push(gate);
    }
    let (done_tx, done_rx) = mpsc::channel();
    let dropper = std::thread::spawn(move || {
        drop(streams);
        done_tx.send(()).unwrap();
    });
    let returned = done_rx.recv_timeout(Duration::from_secs(20));
    let retained = budget.live_decoders();
    for gate in gates {
        gate.release();
    }
    dropper.join().unwrap();
    wait_for_budget(&budget);
    assert!(
        returned.is_ok(),
        "scene drop waited for individual decoders"
    );
    assert_eq!(retained, 4, "unfinished decoders lost their leases");
}

/// A worker with no interrupt handle is retired immediately,
/// then finishes normally once the decode it was blocked in is released.
#[test]
fn dropping_a_deaf_stream_does_not_wait_for_its_decoder() {
    crate::stream::shutdown_workload::detached(false);
}

/// A detached worker owns the lease for the decoder it still runs, and returns
/// that room only after the blocked decode is released and the worker exits.
#[test]
fn a_detached_worker_keeps_its_decode_budget_lease() {
    let (mut stream, gate, dropped, budget) = blocking_stream(false);
    enter_blocked_decode(&mut stream, &gate);

    drop(stream);
    let live_while_blocked = budget.live_decoders();

    gate.release();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dropped.load(Ordering::Acquire) || budget.live_decoders() != 0 {
        assert!(Instant::now() < deadline, "detached worker did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }

    assert_eq!(live_while_blocked, 1, "lease returned before worker exit");
    assert_eq!(budget.live_decoders(), 0, "worker did not return its lease");
}

/// A worker drops its decoder while its lease still counts it.
#[test]
fn an_idle_worker_returns_its_lease_after_its_decoder() {
    let (stream, _gate, live_at_drop) = witnessed_stream(true);

    drop(stream);

    assert_eq!(
        live_at_drop.recv_timeout(Duration::from_secs(5)),
        Ok(1),
        "lease returned before the decoder dropped"
    );
}

/// A detached worker, too, drops its decoder while its lease still counts it.
#[test]
fn a_detached_worker_returns_its_lease_after_its_decoder() {
    let (mut stream, gate, live_at_drop) = witnessed_stream(false);
    enter_blocked_decode(&mut stream, &gate);

    drop(stream);
    gate.release();

    assert_eq!(
        live_at_drop.recv_timeout(Duration::from_secs(5)),
        Ok(1),
        "lease returned before the decoder dropped"
    );
}

#[test]
fn response_disconnect_does_not_join_a_blocked_decoder_destructor() {
    let decode_budget = budget();
    let decode_gate = Arc::new(Gate::default());
    decode_gate.release();
    let drop_gate = Arc::new(Gate::default());
    let dropped = Arc::new(AtomicBool::new(false));
    let decoder = BlockingDecoder {
        gate: decode_gate,
        dropped: Arc::clone(&dropped),
        interruptible: false,
        failure_count: None,
        frame_after_release: None,
        returned_frame: Arc::new(AtomicBool::new(false)),
        live_at_drop: None,
        drop_gate: Some(Arc::clone(&drop_gate)),
    };
    let mut stream = StreamState::over_decoder(
        clip(),
        decode_budget.reserve().expect("reserve decoder"),
        Box::new(decoder),
        Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    )
    .expect("start worker");
    stream
        .frame_at_blocking(0.0)
        .expect("decode returns immediately");
    let (completed_tx, completed_rx) = mpsc::channel();
    let dropper = std::thread::spawn(move || {
        drop(stream);
        let _ = completed_tx.send(());
    });
    drop_gate.wait_until_entered();
    let completion = completed_rx.recv_timeout(Duration::from_secs(20));
    let live_while_blocked = decode_budget.live_decoders();
    let destroyed_while_blocked = dropped.load(Ordering::Acquire);
    // Release even on regression so a failed assertion leaves no stuck worker.
    drop_gate.release();
    dropper.join().expect("dropper exits");
    wait_for_budget(&decode_budget);
    crate::worker::reap();

    completion.expect("stream drop waited for decoder destruction");
    assert_eq!(live_while_blocked, 1, "lease escaped a live destructor");
    assert!(!destroyed_while_blocked);
    assert!(dropped.load(Ordering::Acquire));
}

/// One hundred drops alternate a failure produced by the shutdown interrupt
/// with a failure already returning as shutdown begins.
#[test]
fn decoder_failure_during_shutdown_is_bounded_across_100_races() {
    crate::stream::shutdown_workload::failure_races(false);
}
