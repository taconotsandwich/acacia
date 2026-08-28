use std::sync::Condvar;

use crate::decode::{VideoAudioMetadata, VideoAudioTrack};
use crate::format::{VideoCodec, VideoContainer};

#[derive(Default)]
struct Gate {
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

    fn wait_until_entered(&self) {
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
}

impl Drop for BlockingDecoder {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}

impl VideoDecoder for BlockingDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        self.gate.block();
        Ok(None)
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

    fn audio(&self) -> Option<VideoAudioTrack> {
        None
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

fn blocking_stream(
    interruptible: bool,
) -> (
    StreamState,
    Arc<Gate>,
    Arc<AtomicBool>,
    Arc<DecodeBudget>,
) {
    let gate = Arc::new(Gate::default());
    let dropped = Arc::new(AtomicBool::new(false));
    let budget = budget();
    let lease = budget.reserve().expect("budget room for the decoder");
    let decoder = BlockingDecoder {
        gate: Arc::clone(&gate),
        dropped: Arc::clone(&dropped),
        interruptible,
    };
    let stream = StreamState::over_decoder(
        clip(),
        lease,
        Box::new(decoder),
        Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    )
    .expect("decoder worker starts");
    (stream, gate, dropped, budget)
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

/// An interruptible worker blocked inside decode is interrupted and joined,
/// so its decoder has already gone away when stream teardown returns.
#[test]
fn dropping_an_interruptible_stream_joins_its_blocked_worker() {
    let (mut stream, gate, dropped, _budget) = blocking_stream(true);
    enter_blocked_decode(&mut stream, &gate);

    let started = Instant::now();
    drop(stream);
    let elapsed = started.elapsed();

    assert!(dropped.load(Ordering::Acquire), "worker was detached");
    assert!(
        elapsed < SHUTDOWN_BUDGET / 2,
        "interruptible teardown took {elapsed:?}"
    );
}

/// A worker with no interrupt handle is detached after the shutdown budget,
/// then finishes normally once the decode it was blocked in is released.
#[test]
fn dropping_a_deaf_stream_walks_away_after_the_shutdown_budget() {
    let (mut stream, gate, dropped, _budget) = blocking_stream(false);
    enter_blocked_decode(&mut stream, &gate);

    let started = Instant::now();
    drop(stream);
    let elapsed = started.elapsed();
    let dropped_before_release = dropped.load(Ordering::Acquire);

    gate.release();
    wait_until_dropped(&dropped);

    assert!(
        elapsed >= SHUTDOWN_BUDGET,
        "deaf worker was abandoned after only {elapsed:?}"
    );
    assert!(
        elapsed <= SHUTDOWN_BUDGET + Duration::from_secs(1),
        "bounded teardown took {elapsed:?}"
    );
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
