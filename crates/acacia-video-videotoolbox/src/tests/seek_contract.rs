use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::Duration;

use acacia_video::decode::av1::Av1Backend;
use acacia_video::{
    BackendId, BackendPolicy, BackendRegistry, DeclineReason, DecodeBackend, DecodeOptions,
    DecodeRequest, MemorySource, SelectionError, Unsupported, VideoCodec, VideoContainer,
    VideoDecoder, VideoError, VideoFrame, VideoSource,
};

use super::backend;

const WEBM: &[u8] =
    include_bytes!("../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_opus.webm");
const MP4: &[u8] =
    include_bytes!("../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");
const LONG_GOP_MP4: &[u8] =
    include_bytes!("../../../acacia-video/src/decode/fixtures/contracts/seek_av1_long_gop.mp4");
const FRAME_EPSILON: f64 = 1.0e-6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixture {
    WebM,
    Mp4,
    LongGopMp4,
}

impl Fixture {
    const ALL: [Self; 3] = [Self::WebM, Self::Mp4, Self::LongGopMp4];

    fn name(self) -> &'static str {
        match self {
            Self::WebM => "tiny AV1 WebM",
            Self::Mp4 => "tiny AV1 MP4",
            Self::LongGopMp4 => "long-GOP AV1 MP4",
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::WebM => WEBM,
            Self::Mp4 => MP4,
            Self::LongGopMp4 => LONG_GOP_MP4,
        }
    }

    fn container(self) -> VideoContainer {
        match self {
            Self::WebM => VideoContainer::WebM,
            Self::Mp4 | Self::LongGopMp4 => VideoContainer::Mp4,
        }
    }

    fn dimensions(self) -> (u32, u32) {
        match self {
            Self::WebM | Self::Mp4 => (64, 64),
            Self::LongGopMp4 => (640, 360),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct FrameStamp {
    pts: f64,
    duration: f64,
}

struct ContractCase {
    backend: BackendId,
    fixture: Fixture,
    duration: f64,
    reference: Vec<FrameStamp>,
    decoder: Box<dyn VideoDecoder>,
}

struct GatedSource {
    bytes: &'static [u8],
    gate: Arc<ReadGate>,
}

impl std::fmt::Debug for GatedSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GatedSource")
            .field("size", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl VideoSource for GatedSource {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, VideoError> {
        self.gate.block_if_armed();
        let Ok(offset) = usize::try_from(offset) else {
            return Ok(0);
        };
        let Some(available) = self.bytes.get(offset..) else {
            return Ok(0);
        };
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }
}

#[derive(Default)]
struct ReadGate {
    state: Mutex<ReadGateState>,
    changed: Condvar,
}

#[derive(Default)]
struct ReadGateState {
    armed: bool,
    blocked: bool,
    released: bool,
}

impl ReadGate {
    fn arm(&self) {
        let mut state = self.state.lock().expect("read gate lock");
        assert!(!state.armed && !state.blocked, "read gate already armed");
        state.armed = true;
    }

    fn block_if_armed(&self) {
        let mut state = self.state.lock().expect("read gate lock");
        if !state.armed {
            return;
        }
        state.blocked = true;
        self.changed.notify_all();
        while !state.released {
            state = self.changed.wait(state).expect("read gate wait");
        }
        state.armed = false;
        state.blocked = false;
        state.released = false;
    }

    fn wait_until_blocked(&self) {
        let state = self.state.lock().expect("read gate lock");
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(5), |state| !state.blocked)
            .expect("read gate wait");
        assert!(
            state.blocked && !timeout.timed_out(),
            "decode-forward did not reach the gated source read"
        );
    }

    fn release(&self) {
        let mut state = self.state.lock().expect("read gate lock");
        assert!(state.blocked, "release before source read blocked");
        state.released = true;
        self.changed.notify_all();
    }
}

#[test]
fn a_seek_inside_a_frame_interval_yields_that_frame() {
    for_each_contract_case(|mut case| {
        let index = middle_index(&case.reference);
        let expected = case.reference[index];
        let target = interior(expected);

        case.decoder.seek(target).unwrap_or_else(|error| {
            panic!(
                "{} {} seek to {target}: {error}",
                case.backend,
                case.fixture.name()
            )
        });
        let actual = next_stamp(&mut case.decoder, case.backend, case.fixture);

        assert_same_frame(actual, expected, case.backend, case.fixture);
        assert!(
            actual.pts <= target && actual.pts + actual.duration > target,
            "{} {} returned [{}, {}) for target {target}",
            case.backend,
            case.fixture.name(),
            actual.pts,
            actual.pts + actual.duration,
        );
    });
}

#[test]
fn a_seek_to_exactly_zero_yields_the_first_frame() {
    for_each_contract_case(|mut case| {
        case.decoder.seek(0.0).unwrap_or_else(|error| {
            panic!(
                "{} {} seek to zero: {error}",
                case.backend,
                case.fixture.name()
            )
        });
        let actual = next_stamp(&mut case.decoder, case.backend, case.fixture);
        assert_same_frame(actual, case.reference[0], case.backend, case.fixture);
    });
}

#[test]
fn a_seek_to_exactly_the_duration_holds_the_last_frame() {
    for_each_contract_case(|mut case| {
        case.decoder.seek(case.duration).unwrap_or_else(|error| {
            panic!(
                "{} {} seek to duration {}: {error}",
                case.backend,
                case.fixture.name(),
                case.duration,
            )
        });
        let actual = next_stamp(&mut case.decoder, case.backend, case.fixture);
        let expected = *case.reference.last().expect("fixture has frames");
        assert_same_frame(actual, expected, case.backend, case.fixture);
    });
}

#[test]
fn a_seek_past_the_duration_is_clamped_to_the_last_frame() {
    for_each_contract_case(|mut case| {
        let requested = case.duration + case.reference[0].duration * 4.0;
        case.decoder.seek(requested).unwrap_or_else(|error| {
            panic!(
                "{} {} seek past duration to {requested}: {error}",
                case.backend,
                case.fixture.name(),
            )
        });
        let actual = next_stamp(&mut case.decoder, case.backend, case.fixture);
        let expected = *case.reference.last().expect("fixture has frames");
        assert_same_frame(actual, expected, case.backend, case.fixture);
    });
}

#[test]
fn frames_after_a_seek_resume_in_presentation_order_without_pre_seek_output() {
    for_each_contract_case(|mut case| {
        let index = middle_index(&case.reference).saturating_sub(1);
        let target = interior(case.reference[index]);
        // On the long fixture VideoToolbox fills its sixteen-picture reorder
        // window while producing this frame. The seek therefore has real old
        // output to drain rather than an untouched session that cannot leak.
        let _ = next_stamp(&mut case.decoder, case.backend, case.fixture);
        case.decoder.seek(target).unwrap_or_else(|error| {
            panic!(
                "{} {} seek to {target}: {error}",
                case.backend,
                case.fixture.name()
            )
        });

        let resumed = drain_stamps(&mut case.decoder, case.backend, case.fixture);
        let expected = &case.reference[index..];
        assert_eq!(
            resumed.len(),
            expected.len(),
            "{} {} resumed with the wrong number of frames",
            case.backend,
            case.fixture.name(),
        );
        for (actual, expected) in resumed.iter().zip(expected) {
            assert_same_frame(*actual, *expected, case.backend, case.fixture);
            assert!(
                actual.pts + FRAME_EPSILON >= case.reference[index].pts,
                "{} {} emitted pre-seek frame at {} after landing at {}",
                case.backend,
                case.fixture.name(),
                actual.pts,
                case.reference[index].pts,
            );
        }
        assert!(
            resumed.windows(2).all(|pair| pair[0].pts <= pair[1].pts),
            "{} {} resumed out of presentation order: {resumed:?}",
            case.backend,
            case.fixture.name(),
        );
    });
}

#[test]
fn an_immediate_backward_then_forward_seek_only_presents_the_forward_target() {
    for_each_contract_case(|mut case| {
        let late = case.reference.len() - 2;
        let backward = 1;
        let forward = middle_index(&case.reference);

        case.decoder
            .seek(interior(case.reference[late]))
            .unwrap_or_else(|error| panic!("{} initial seek: {error}", case.backend));
        let _ = next_stamp(&mut case.decoder, case.backend, case.fixture);

        let backend = case.backend;
        let fixture = case.fixture;
        let (request_tx, request_rx) = mpsc::channel();
        let (response_tx, response_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut decoder = case.decoder;
            for (generation, target) in request_rx {
                let result = decoder.seek(target).and_then(|()| decoder.next_frame());
                if response_tx.send((generation, result)).is_err() {
                    break;
                }
            }
        });

        request_tx
            .send((1_u64, interior(case.reference[backward])))
            .expect("request backward seek");
        request_tx
            .send((2_u64, interior(case.reference[forward])))
            .expect("supersede with forward seek");

        let mut saw_superseded = false;
        let presented = loop {
            let (generation, result) = response_rx.recv().expect("seek worker response");
            if generation != 2 {
                saw_superseded = true;
                continue;
            }
            break result
                .unwrap_or_else(|error| {
                    panic!("{backend} {} forward seek: {error}", fixture.name())
                })
                .map(stamp)
                .unwrap_or_else(|| panic!("{backend} {} forward seek ended", fixture.name()));
        };
        assert!(saw_superseded, "the intermediate seek did not start");
        assert_same_frame(presented, case.reference[forward], backend, fixture);
        drop(request_tx);
        worker.join().expect("seek worker exits");
        while let Ok((generation, _)) = response_rx.try_recv() {
            assert_eq!(generation, 2, "an intermediate frame reached the caller");
        }
    });
}

#[test]
fn repeated_scrub_seeks_leave_ordinary_playback_usable() {
    for_each_contract_case(|mut case| {
        let scrub = [
            case.reference.len() - 2,
            1,
            middle_index(&case.reference),
            0,
        ];
        for index in scrub.into_iter().cycle().take(24) {
            case.decoder
                .seek(interior(case.reference[index]))
                .unwrap_or_else(|error| panic!("{} scrub seek: {error}", case.backend));
            // The stream generation discards these superseded responses. Pulling
            // them here makes each backend populate its real reorder/DPB state
            // before the following seek has to flush it.
            let _ = next_stamp(&mut case.decoder, case.backend, case.fixture);
        }

        let resume = 1;
        case.decoder
            .seek(interior(case.reference[resume]))
            .unwrap_or_else(|error| panic!("{} final scrub seek: {error}", case.backend));
        let resumed = drain_stamps(&mut case.decoder, case.backend, case.fixture);
        let expected = &case.reference[resume..];
        assert_eq!(resumed.len(), expected.len());
        for (actual, expected) in resumed.iter().zip(expected) {
            assert_same_frame(*actual, *expected, case.backend, case.fixture);
        }
    });
}

#[test]
fn an_interrupt_during_seek_decode_forward_stops_it_without_poisoning_the_decoder() {
    let fixture = Fixture::LongGopMp4;
    let inventory = backend_inventory();
    let compiled: Vec<_> = inventory
        .iter()
        .filter_map(|(_, backend)| backend.clone())
        .collect();
    let mut canonical = open_forced(&compiled, BackendId::Av1Software, fixture)
        .expect("software opens the interrupt fixture");
    let reference = drain_stamps(&mut canonical, BackendId::Av1Software, fixture);
    assert!(
        reference.len() > 16,
        "interrupt fixture must outlive the hardware reorder window"
    );
    let target = interior(reference[middle_index(&reference)]);
    let mut exercised = 0;

    for (backend, available) in inventory {
        if available.is_none() {
            report_absent(backend, "not compiled for this target");
            continue;
        }
        let gate = Arc::new(ReadGate::default());
        let source: Arc<dyn VideoSource> = Arc::new(GatedSource {
            bytes: fixture.bytes(),
            gate: Arc::clone(&gate),
        });
        let Some(mut decoder) = open_forced_source(&compiled, backend, fixture, source) else {
            continue;
        };
        decoder
            .seek(target)
            .unwrap_or_else(|error| panic!("{backend} {} seek: {error}", fixture.name()));
        let interrupt = decoder
            .interrupt_handle()
            .unwrap_or_else(|| panic!("{backend} exposes no seek interrupt"));
        gate.arm();
        let worker = std::thread::spawn(move || {
            let result = decoder.next_frame();
            (decoder, result)
        });

        // The source read blocks after codec state has begun advancing. Pulling
        // the interrupt there proves recovery from a partial decode-forward,
        // not merely acknowledgement of a flag set between operations.
        gate.wait_until_blocked();
        interrupt.interrupt();
        gate.release();
        let (mut decoder, interrupted) = worker.join().expect("seek worker exits");
        assert!(
            matches!(interrupted, Err(VideoError::Interrupted)),
            "{} {} returned {interrupted:?} after interruption",
            backend,
            fixture.name(),
        );

        decoder.seek(target).unwrap_or_else(|error| {
            panic!(
                "{backend} {} did not recover for a new seek: {error}",
                fixture.name()
            )
        });
        let actual = next_stamp(&mut decoder, backend, fixture);
        let expected = reference[middle_index(&reference)];
        assert_same_frame(actual, expected, backend, fixture);
        exercised += 1;
    }

    assert!(exercised > 0, "interrupt contract exercised no backend");
}

fn for_each_contract_case(mut assertion: impl FnMut(ContractCase)) {
    let inventory = backend_inventory();
    let compiled: Vec<_> = inventory
        .iter()
        .filter_map(|(_, backend)| backend.clone())
        .collect();
    let mut exercised = 0;

    for fixture in Fixture::ALL {
        let mut canonical = open_forced(&compiled, BackendId::Av1Software, fixture)
            .expect("the terminal software backend opens every contract fixture");
        let duration = canonical.duration();
        let reference = drain_stamps(&mut canonical, BackendId::Av1Software, fixture);
        assert!(
            reference.len() >= 5,
            "{} needs at least five frames for seek coverage",
            fixture.name(),
        );

        for (id, backend) in &inventory {
            if backend.is_none() {
                report_absent(*id, "not compiled for this target");
                continue;
            }
            let Some(decoder) = open_forced(&compiled, *id, fixture) else {
                continue;
            };
            assert!(
                (decoder.duration() - duration).abs() <= FRAME_EPSILON,
                "{} {} duration {} differs from canonical {duration}",
                id,
                fixture.name(),
                decoder.duration(),
            );
            assertion(ContractCase {
                backend: *id,
                fixture,
                duration,
                reference: reference.clone(),
                decoder,
            });
            exercised += 1;
        }
    }

    assert!(exercised > 0, "the seek contract exercised no backend");
}

fn backend_inventory() -> Vec<(BackendId, Option<Arc<dyn DecodeBackend>>)> {
    vec![
        (BackendId::VideoToolbox, backend()),
        (
            BackendId::Av1Software,
            Some(Arc::new(Av1Backend) as Arc<dyn DecodeBackend>),
        ),
    ]
}

fn open_forced(
    compiled: &[Arc<dyn DecodeBackend>],
    id: BackendId,
    fixture: Fixture,
) -> Option<Box<dyn VideoDecoder>> {
    let source: Arc<dyn VideoSource> = MemorySource::new(fixture.bytes());
    open_forced_source(compiled, id, fixture, source)
}

fn open_forced_source(
    compiled: &[Arc<dyn DecodeBackend>],
    id: BackendId,
    fixture: Fixture,
    source: Arc<dyn VideoSource>,
) -> Option<Box<dyn VideoDecoder>> {
    let registry = BackendRegistry::new(compiled.to_vec())
        .expect("compiled backends include one terminal backend")
        .with_policy(BackendPolicy::default().force(id));
    let (width, height) = fixture.dimensions();
    let request = DecodeRequest::new(VideoCodec::Av1, fixture.container(), width, height);
    match registry.open(&request, source, DecodeOptions::default()) {
        Ok((decoder, selection)) => {
            assert_eq!(selection.chosen, id, "forced backend must not fall back");
            Some(decoder)
        }
        Err(SelectionError::NoBackend(declined)) => {
            let reason = declined
                .iter()
                .find(|declined| declined.backend == id)
                .map(|declined| &declined.reason);
            match reason {
                Some(DeclineReason::Probe(Unsupported::NoDeviceSupport(detail))) => {
                    report_absent(id, detail);
                    None
                }
                _ => panic!(
                    "forced backend {id} unexpectedly declined {}: {declined:?}",
                    fixture.name(),
                ),
            }
        }
        Err(error) => panic!("force {id} for {}: {error}", fixture.name()),
    }
}

fn report_absent(id: BackendId, reason: &str) {
    static REPORTED: OnceLock<Mutex<BTreeSet<BackendId>>> = OnceLock::new();
    let reported = REPORTED.get_or_init(|| Mutex::new(BTreeSet::new()));
    let mut reported = reported.lock().expect("absence report lock");
    if reported.insert(id) {
        // A raw stderr writer bypasses libtest's passing-test capture. Absence
        // is inventory, not a backend-specific test returned early and counted
        // as a pass, so it must stay visible in an ordinary `cargo test` run.
        let stderr = std::io::stderr();
        let mut stderr = stderr.lock();
        writeln!(stderr, "seek contract: {id} absent -- {reason}")
            .expect("write backend absence report");
    }
}

fn drain_stamps(
    decoder: &mut Box<dyn VideoDecoder>,
    backend: BackendId,
    fixture: Fixture,
) -> Vec<FrameStamp> {
    let mut frames = Vec::new();
    loop {
        match decoder.next_frame() {
            Ok(Some(frame)) => frames.push(stamp(frame)),
            Ok(None) => return frames,
            Err(error) => panic!("{backend} {} decode: {error}", fixture.name()),
        }
    }
}

fn next_stamp(
    decoder: &mut Box<dyn VideoDecoder>,
    backend: BackendId,
    fixture: Fixture,
) -> FrameStamp {
    decoder
        .next_frame()
        .unwrap_or_else(|error| panic!("{backend} {} decode: {error}", fixture.name()))
        .map(stamp)
        .unwrap_or_else(|| panic!("{backend} {} ended before the seek landed", fixture.name()))
}

fn stamp(frame: VideoFrame) -> FrameStamp {
    FrameStamp {
        pts: frame.pts,
        duration: frame.duration,
    }
}

fn middle_index(frames: &[FrameStamp]) -> usize {
    frames.len() / 2
}

fn interior(frame: FrameStamp) -> f64 {
    frame.pts + frame.duration * 0.5
}

fn assert_same_frame(
    actual: FrameStamp,
    expected: FrameStamp,
    backend: BackendId,
    fixture: Fixture,
) {
    assert!(
        (actual.pts - expected.pts).abs() <= FRAME_EPSILON
            && (actual.duration - expected.duration).abs() <= FRAME_EPSILON,
        "{backend} {} returned {actual:?}, expected {expected:?}",
        fixture.name(),
    );
}
