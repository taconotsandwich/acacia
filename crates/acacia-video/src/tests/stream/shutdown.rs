use std::sync::Condvar;

use crate::decode::VideoAudioMetadata;
use crate::format::{VideoCodec, VideoContainer};

#[derive(Default)]
pub(crate) struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    entered: bool,
    released: bool,
}

impl Gate {
    fn block(&self) {
        let mut state = self.state.lock().expect("gate mutex is not poisoned");
        state.entered = true;
        self.changed.notify_all();
        while !state.released {
            state = self
                .changed
                .wait(state)
                .expect("gate mutex is not poisoned");
        }
    }

    pub(crate) fn wait_until_entered(&self) {
        let state = self.state.lock().expect("gate mutex is not poisoned");
        let (state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(5), |state| !state.entered)
            .expect("gate mutex is not poisoned");
        assert!(state.entered, "decoder did not enter next_frame");
    }

    fn release(&self) {
        let mut state = self.state.lock().expect("gate mutex is not poisoned");
        state.released = true;
        self.changed.notify_all();
    }
}

impl DecodeInterrupt for Gate {
    fn interrupt(&self) {
        self.release();
    }

    fn is_interrupted(&self) -> bool {
        self.state
            .lock()
            .expect("gate mutex is not poisoned")
            .released
    }
}

struct BlockingDecoder {
    gate: Arc<Gate>,
    dropped: Arc<AtomicBool>,
    interruptible: bool,
    failure_count: Option<Arc<AtomicUsize>>,
    frame_after_release: Option<VideoFrame>,
    returned_frame: Arc<AtomicBool>,
    /// Where to report how many decoders the budget still counts as this one
    /// drops -- which has to include this one.
    live_at_drop: Option<(Arc<DecodeBudget>, mpsc::Sender<u32>)>,
    drop_gate: Option<Arc<Gate>>,
}

impl Drop for BlockingDecoder {
    fn drop(&mut self) {
        if let Some(gate) = &self.drop_gate {
            gate.block();
        }
        if let Some((budget, report)) = &self.live_at_drop {
            let _ = report.send(budget.live_decoders());
        }
        self.dropped.store(true, Ordering::Release);
    }
}

impl VideoDecoder for BlockingDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        self.gate.block();
        if let Some(failure_count) = &self.failure_count {
            failure_count.fetch_add(1, Ordering::SeqCst);
            return Err(VideoError::Decode("shutdown race failure".into()));
        }
        let frame = self.frame_after_release.take();
        if frame.is_some() {
            self.returned_frame.store(true, Ordering::Release);
        }
        Ok(frame)
    }

    fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (1, 1)
    }

    fn frame_rate(&self) -> f32 {
        25.0
    }

    fn duration(&self) -> f64 {
        0.04
    }

    fn frame_count(&self) -> Option<usize> {
        Some(1)
    }

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        None
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }

    fn container(&self) -> VideoContainer {
        VideoContainer::WebM
    }

    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt + Send + Sync>> {
        self.interruptible
            .then(|| Arc::clone(&self.gate) as Arc<dyn DecodeInterrupt + Send + Sync>)
    }
}

fn blocking_stream_over(
    clip: Arc<VideoClip>,
    budget: &Arc<DecodeBudget>,
    interruptible: bool,
    frame_after_release: Option<VideoFrame>,
    live_at_drop: Option<mpsc::Sender<u32>>,
) -> (StreamState, Arc<Gate>, Arc<AtomicBool>, Arc<AtomicBool>) {
    let gate = Arc::new(Gate::default());
    let dropped = Arc::new(AtomicBool::new(false));
    let returned_frame = Arc::new(AtomicBool::new(false));
    let lease = budget.reserve().expect("budget room for the decoder");
    let decoder = BlockingDecoder {
        gate: Arc::clone(&gate),
        dropped: Arc::clone(&dropped),
        interruptible,
        failure_count: None,
        frame_after_release,
        returned_frame: Arc::clone(&returned_frame),
        live_at_drop: live_at_drop.map(|report| (Arc::clone(budget), report)),
        drop_gate: None,
    };
    let stream = StreamState::over_decoder(
        clip,
        lease,
        Box::new(decoder),
        Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    )
    .expect("decoder worker starts");
    (stream, gate, dropped, returned_frame)
}

#[cfg(feature = "ui")]
pub(crate) fn gated_stream_for_clip(
    clip: Arc<VideoClip>,
    budget: &Arc<DecodeBudget>,
    stale_frame: VideoFrame,
) -> (StreamState, Arc<Gate>, Arc<AtomicBool>, Arc<AtomicBool>) {
    let decoder_frame = stale_frame.clone();
    let (mut stream, gate, dropped, returned_frame) =
        blocking_stream_over(clip, budget, true, Some(decoder_frame), None);
    stream.current = Some(stale_frame);
    stream.revision = 1;
    (stream, gate, dropped, returned_frame)
}

fn blocking_stream(
    interruptible: bool,
) -> (StreamState, Arc<Gate>, Arc<AtomicBool>, Arc<DecodeBudget>) {
    let budget = budget();
    let (stream, gate, dropped, _returned_frame) =
        blocking_stream_over(clip(), &budget, interruptible, None, None);
    (stream, gate, dropped, budget)
}

/// A blocking stream whose decoder reports, as it drops, how many decoders its
/// budget still counts.
fn witnessed_stream(interruptible: bool) -> (StreamState, Arc<Gate>, mpsc::Receiver<u32>) {
    let (report, live_at_drop) = mpsc::channel();
    let (stream, gate, _dropped, _returned_frame) =
        blocking_stream_over(clip(), &budget(), interruptible, None, Some(report));
    (stream, gate, live_at_drop)
}

fn enter_blocked_decode(stream: &mut StreamState, gate: &Gate) {
    stream.poll_frame(0.0).expect("request blocking decode");
    gate.wait_until_entered();
}

fn wait_until_dropped(dropped: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dropped.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "decoder did not drop");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Dropping an interruptible worker wakes its blocked decode.
#[test]
fn dropping_an_interruptible_stream_releases_its_blocked_worker() {
    let (mut stream, gate, dropped, _budget) = blocking_stream(true);
    enter_blocked_decode(&mut stream, &gate);

    let started = Instant::now();
    drop(stream);
    let elapsed = started.elapsed();

    wait_until_dropped(&dropped);
    assert!(
        elapsed < Duration::from_millis(25),
        "interruptible teardown took {elapsed:?}"
    );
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
    stream.seek_frame(0.02).expect("queue seek behind blocked decode");
    assert!(stream.pending_request.is_none(), "seek must reach worker queue");

    drop(stream);
    wait_until_dropped(&dropped);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "shutdown started a queued decode");
    wait_for_budget(&budget);
    assert_eq!(budget.live_decoders(), 0);
}

#[test]
fn dropping_a_scene_retires_all_workers_before_waiting_for_any_decoder() {
    let budget = budget();
    let mut streams = Vec::new();
    let mut gates = Vec::new();
    for _ in 0..4 {
        let (mut stream, gate, _, _) =
            blocking_stream_over(clip(), &budget, false, None, None);
        enter_blocked_decode(&mut stream, &gate);
        streams.push(stream);
        gates.push(gate);
    }
    let (done_tx, done_rx) = mpsc::channel();
    let dropper = std::thread::spawn(move || {
        drop(streams);
        done_tx.send(()).unwrap();
    });
    let returned = done_rx.recv_timeout(Duration::from_millis(100));
    let retained = budget.live_decoders();
    for gate in gates {
        gate.release();
    }
    dropper.join().unwrap();
    wait_for_budget(&budget);
    assert!(returned.is_ok(), "scene drop waited for individual decoders");
    assert_eq!(retained, 4, "unfinished decoders lost their leases");
}

/// A worker with no interrupt handle is retired immediately,
/// then finishes normally once the decode it was blocked in is released.
#[test]
fn dropping_a_deaf_stream_does_not_wait_for_its_decoder() {
    let (mut stream, gate, dropped, _budget) = blocking_stream(false);
    enter_blocked_decode(&mut stream, &gate);

    let started = Instant::now();
    drop(stream);
    let elapsed = started.elapsed();
    let dropped_before_release = dropped.load(Ordering::Acquire);

    gate.release();
    wait_until_dropped(&dropped);

    assert!(elapsed < Duration::from_millis(25), "stream drop waited: {elapsed:?}");
    assert!(!dropped_before_release, "deaf worker was joined");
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
    stream.frame_at_blocking(0.0).expect("decode returns immediately");
    let (completed_tx, completed_rx) = mpsc::channel();
    let dropper = std::thread::spawn(move || {
        let started = Instant::now();
        drop(stream);
        let _ = completed_tx.send(started.elapsed());
    });
    drop_gate.wait_until_entered();
    let completion = completed_rx.recv_timeout(Duration::from_secs(1));
    let live_while_blocked = decode_budget.live_decoders();
    let destroyed_while_blocked = dropped.load(Ordering::Acquire);
    // Release even on regression so a failed assertion leaves no stuck worker.
    drop_gate.release();
    dropper.join().expect("dropper exits");
    wait_for_budget(&decode_budget);
    crate::worker::reap();

    let elapsed = completion.expect("stream drop waited for decoder destruction");
    assert!(elapsed <= Duration::from_secs(1));
    assert_eq!(live_while_blocked, 1, "lease escaped a live destructor");
    assert!(!destroyed_while_blocked);
    assert!(dropped.load(Ordering::Acquire));
}

/// One hundred drops alternate a failure produced by the shutdown interrupt
/// with a failure already returning as shutdown begins.
#[test]
fn decoder_failure_during_shutdown_is_bounded_across_100_races() {
    const RACES: usize = 100;
    const DROP_LIMIT: Duration = Duration::from_secs(1);

    let failures = Arc::new(AtomicUsize::new(0));
    let mut longest_drop = Duration::ZERO;
    let mut longest_drop_race = 0;
    for race in 0..RACES {
        let gate = Arc::new(Gate::default());
        let dropped = Arc::new(AtomicBool::new(false));
        let decode_budget = budget();
        let lease = decode_budget
            .reserve()
            .expect("budget room for failing decoder");
        let decoder = BlockingDecoder {
            gate: Arc::clone(&gate),
            dropped: Arc::clone(&dropped),
            interruptible: true,
            failure_count: Some(Arc::clone(&failures)),
            frame_after_release: None,
            returned_frame: Arc::new(AtomicBool::new(false)),
            live_at_drop: None,
            drop_gate: None,
        };
        let mut stream = StreamState::over_decoder(
            clip(),
            lease,
            Box::new(decoder),
            Selection {
                chosen: BackendId::Av1Software,
                declined: Vec::new(),
            },
        )
        .expect("failing decoder worker starts");
        enter_blocked_decode(&mut stream, &gate);

        if race % 2 == 1 {
            gate.release();
            let deadline = Instant::now() + DROP_LIMIT;
            while failures.load(Ordering::SeqCst) <= race {
                assert!(
                    Instant::now() < deadline,
                    "shutdown race {race} decoder did not report failure within {} ms",
                    DROP_LIMIT.as_millis()
                );
                std::thread::yield_now();
            }
        }

        let (completed_tx, completed_rx) = std::sync::mpsc::sync_channel(1);
        let started = Instant::now();
        let dropper = std::thread::spawn(move || {
            drop(stream);
            let _ = completed_tx.send(());
        });
        match completed_rx.recv_timeout(DROP_LIMIT) {
            Ok(()) => dropper
                .join()
                .unwrap_or_else(|_| panic!("shutdown race {race} dropper panicked")),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
                "shutdown race {race} drop exceeded {} ms",
                DROP_LIMIT.as_millis()
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                dropper
                    .join()
                    .unwrap_or_else(|_| panic!("shutdown race {race} dropper panicked"));
                panic!("shutdown race {race} dropper disconnected before reporting completion");
            }
        }
        let elapsed = started.elapsed();
        if elapsed > longest_drop {
            longest_drop = elapsed;
            longest_drop_race = race;
        }
        let deadline = Instant::now() + DROP_LIMIT;
        while !dropped.load(Ordering::Acquire) {
            assert!(
                Instant::now() < deadline,
                "shutdown race {race} decoder did not drop within the {} ms threshold",
                DROP_LIMIT.as_millis()
            );
            std::thread::yield_now();
        }
        let deadline = Instant::now() + DROP_LIMIT;
        while decode_budget.live_decoders() != 0 {
            assert!(
                Instant::now() < deadline,
                "shutdown race {race} kept {} decoder lease(s) past the {} ms threshold",
                decode_budget.live_decoders(),
                DROP_LIMIT.as_millis()
            );
            std::thread::yield_now();
        }
    }

    println!(
        "shutdown_failure races={RACES} failures={} longest_drop_race={longest_drop_race} longest_drop_ms={} threshold_ms={}",
        failures.load(Ordering::SeqCst),
        longest_drop.as_millis(),
        DROP_LIMIT.as_millis()
    );
    assert_eq!(failures.load(Ordering::SeqCst), RACES);
    assert!(
        longest_drop <= DROP_LIMIT,
        "shutdown race {longest_drop_race} took {} ms; threshold is {} ms",
        longest_drop.as_millis(),
        DROP_LIMIT.as_millis()
    );
}
