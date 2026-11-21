use super::StreamState;
use crate::{
    clip::VideoClip,
    decode::{
        DecodeInterrupt, VideoAudioMetadata, VideoDecoder, VideoError, VideoFrame,
        budget::DecodeBudget,
        registry::{BackendId, Selection},
    },
    format::{VideoCodec, VideoContainer},
};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub(crate) fn clip() -> Arc<VideoClip> {
    Arc::new(
        VideoClip::from_bytes(include_bytes!("../decode/fixtures/stereo_audio.webm"))
            .expect("clip loads"),
    )
}

pub(crate) fn budget() -> Arc<DecodeBudget> {
    Arc::new(DecodeBudget::for_host())
}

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
    pub(super) fn block(&self) {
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

    pub(super) fn release(&self) {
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

pub(super) struct BlockingDecoder {
    pub(super) gate: Arc<Gate>,
    pub(super) dropped: Arc<AtomicBool>,
    pub(super) interruptible: bool,
    pub(super) failure_count: Option<Arc<AtomicUsize>>,
    pub(super) frame_after_release: Option<VideoFrame>,
    pub(super) returned_frame: Arc<AtomicBool>,
    /// Where to report how many decoders the budget still counts as this one
    /// drops -- which has to include this one.
    pub(super) live_at_drop: Option<(Arc<DecodeBudget>, mpsc::Sender<u32>)>,
    pub(super) drop_gate: Option<Arc<Gate>>,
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

pub(super) fn blocking_stream_over(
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

#[cfg(all(test, feature = "ui"))]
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

pub(super) fn blocking_stream(
    interruptible: bool,
) -> (StreamState, Arc<Gate>, Arc<AtomicBool>, Arc<DecodeBudget>) {
    let budget = budget();
    let (stream, gate, dropped, _returned_frame) =
        blocking_stream_over(clip(), &budget, interruptible, None, None);
    (stream, gate, dropped, budget)
}

/// A blocking stream whose decoder reports, as it drops, how many decoders its
/// budget still counts.
#[cfg(test)]
pub(super) fn witnessed_stream(
    interruptible: bool,
) -> (StreamState, Arc<Gate>, mpsc::Receiver<u32>) {
    let (report, live_at_drop) = mpsc::channel();
    let (stream, gate, _dropped, _returned_frame) =
        blocking_stream_over(clip(), &budget(), interruptible, None, Some(report));
    (stream, gate, live_at_drop)
}

pub(super) fn enter_blocked_decode(stream: &mut StreamState, gate: &Gate) {
    stream.poll_frame(0.0).expect("request blocking decode");
    gate.wait_until_entered();
}

pub(super) fn wait_until_dropped(dropped: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dropped.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "decoder did not drop");
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(crate) fn wait_for_budget(budget: &DecodeBudget) {
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    loop {
        let observed = budget.live_decoders();
        if observed == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "decoder leases did not return: expected=0 observed={observed} timeout_ms={}",
            timeout.as_millis()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub fn run(timed: bool) -> [Duration; 3] {
    [interruptible(timed), detached(timed), failure_races(timed)]
}

pub(crate) fn interruptible(timed: bool) -> Duration {
    let (mut stream, gate, dropped, budget) = blocking_stream(true);
    enter_blocked_decode(&mut stream, &gate);
    let started = timed.then(Instant::now);
    drop(stream);
    let elapsed = started.map(|start| start.elapsed()).unwrap_or_default();
    wait_until_dropped(&dropped);
    wait_for_budget(&budget);
    elapsed
}

pub(crate) fn detached(timed: bool) -> Duration {
    let (mut stream, gate, dropped, budget) = blocking_stream(false);
    enter_blocked_decode(&mut stream, &gate);
    let started = timed.then(Instant::now);
    drop(stream);
    let elapsed = started.map(|start| start.elapsed()).unwrap_or_default();
    let dropped_before_release = dropped.load(Ordering::Acquire);
    let live_before_release = budget.live_decoders();
    gate.release();
    wait_until_dropped(&dropped);
    wait_for_budget(&budget);
    assert!(!dropped_before_release, "deaf worker was joined");
    assert_eq!(live_before_release, 1, "unfinished worker lost its lease");
    elapsed
}

pub(crate) fn failure_races(timed: bool) -> Duration {
    const RACES: usize = 100;
    const WATCHDOG: Duration = Duration::from_secs(20);
    let failures = Arc::new(AtomicUsize::new(0));
    let mut maximum = Duration::ZERO;
    for race in 0..RACES {
        let gate = Arc::new(Gate::default());
        let dropped = Arc::new(AtomicBool::new(false));
        let budget = budget();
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
            budget.reserve().expect("reserve failing decoder"),
            Box::new(decoder),
            Selection {
                chosen: BackendId::Av1Software,
                declined: Vec::new(),
            },
        )
        .expect("start failing worker");
        enter_blocked_decode(&mut stream, &gate);
        if race % 2 == 1 {
            gate.release();
            let deadline = Instant::now() + WATCHDOG;
            while failures.load(Ordering::SeqCst) <= race {
                assert!(
                    Instant::now() < deadline,
                    "shutdown race {race} never reported failure"
                );
                std::thread::yield_now();
            }
        }
        let (completed, completion) = mpsc::sync_channel(1);
        let started = timed.then(Instant::now);
        let dropper = std::thread::spawn(move || {
            drop(stream);
            let _ = completed.send(());
        });
        let result = completion.recv_timeout(WATCHDOG);
        if result.is_ok() {
            dropper.join().expect("dropper exits");
        }
        result.expect("shutdown drop did not finish before its hang watchdog");
        if let Some(started) = started {
            maximum = maximum.max(started.elapsed());
        }
        wait_until_dropped(&dropped);
        wait_for_budget(&budget);
    }
    assert_eq!(failures.load(Ordering::SeqCst), RACES);
    maximum
}
