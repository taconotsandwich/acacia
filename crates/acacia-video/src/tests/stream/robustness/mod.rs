use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use super::*;
use crate::clip::VideoMetadata;
use crate::decode::av1::Av1Backend;
use crate::decode::limits;
use crate::decode::registry::{BackendRegistry, DecodeOptions, DecodeRequest};
use crate::decode::FramePayload;
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::{FileSource, VideoSource};
use crate::test_allocation::largest_allocation_during;

mod ebml;

const SILENT: &[u8] = include_bytes!("../../../decode/fixtures/silent.webm");
const STEREO: &[u8] = include_bytes!("../../../decode/fixtures/stereo_audio.webm");
const VARIABLE_RATE: &[u8] = include_bytes!("../../../decode/fixtures/variable_frame_rate.webm");
const DAMAGED: &[u8] = include_bytes!("../../../decode/fixtures/damaged.webm");
const TRUNCATED: &[u8] = include_bytes!("../../../decode/fixtures/truncated.webm");
const OVERSIZED_METADATA: &[u8] =
    include_bytes!("../../../decode/fixtures/oversized_metadata.webm");

const OPERATION_BUDGET: Duration = Duration::from_secs(5);
const MAX_SOURCE_READS: usize = 256;
const MAX_SOURCE_BYTES: usize = 1024 * 1024;
const MAX_FRAMES: usize = 64;
const SOURCE_BUDGET_EXHAUSTED: &str = "hostile media source budget exhausted";

#[derive(Debug)]
struct BudgetSource {
    bytes: Arc<[u8]>,
    reads: AtomicUsize,
    bytes_read: AtomicUsize,
    largest_request: AtomicUsize,
}

impl BudgetSource {
    fn new(bytes: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            bytes: bytes.into(),
            reads: AtomicUsize::new(0),
            bytes_read: AtomicUsize::new(0),
            largest_request: AtomicUsize::new(0),
        })
    }
}

impl VideoSource for BudgetSource {
    fn size(&self) -> u64 {
        u64::try_from(self.bytes.len()).unwrap_or(u64::MAX)
    }

    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, VideoError> {
        self.largest_request
            .fetch_max(buffer.len(), Ordering::Relaxed);
        let read = self.reads.fetch_add(1, Ordering::Relaxed) + 1;
        if read > MAX_SOURCE_READS {
            return Err(VideoError::Source(SOURCE_BUDGET_EXHAUSTED.into()));
        }
        let Ok(offset) = usize::try_from(offset) else {
            return Ok(0);
        };
        let Some(available) = self.bytes.get(offset..) else {
            return Ok(0);
        };
        let count = available.len().min(buffer.len());
        if self
            .bytes_read
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current
                    .checked_add(count)
                    .filter(|total| *total <= MAX_SOURCE_BYTES)
            })
            .is_err()
        {
            return Err(VideoError::Source(SOURCE_BUDGET_EXHAUSTED.into()));
        }
        buffer[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }
}

#[derive(Debug)]
struct FrameFact {
    pts: f64,
    duration: f64,
    bytes: usize,
}

#[derive(Debug)]
enum DecodeOutcome {
    Finished(Vec<FrameFact>),
    Failed {
        frames: Vec<FrameFact>,
        error: VideoError,
    },
}

struct Evidence {
    outcome: DecodeOutcome,
    source: Arc<BudgetSource>,
    largest_allocation: usize,
}

struct Measured<T> {
    output: T,
    largest_allocation: usize,
}

fn bounded<T: Send + 'static>(name: &str, run: impl FnOnce() -> T + Send + 'static) -> Measured<T> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name(format!("acacia-video-hostile-{name}"))
        .spawn(move || {
            let (output, largest_allocation) = largest_allocation_during(run);
            sender
                .send(Measured {
                    output,
                    largest_allocation,
                })
                .expect("hostile-media supervisor receives the result");
        })
        .expect("spawn hostile-media operation");
    match receiver.recv_timeout(OPERATION_BUDGET) {
        Ok(measured) => {
            worker
                .join()
                .expect("hostile-media operation does not panic");
            measured
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            worker
                .join()
                .expect("hostile-media operation does not panic");
            unreachable!("a successful worker sends before disconnecting")
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("{name} exceeded its {OPERATION_BUDGET:?} operation budget")
        }
    }
}

fn run_case(name: &str, bytes: Vec<u8>, dimensions: (u32, u32), decode_audio: bool) -> Evidence {
    let source = BudgetSource::new(bytes);
    let worker_source = Arc::clone(&source);
    let measured = bounded(name, move || {
        decode_to_end(worker_source, dimensions, decode_audio)
    });
    Evidence {
        outcome: measured.output,
        source,
        largest_allocation: measured.largest_allocation,
    }
}

fn decode_to_end(
    source: Arc<BudgetSource>,
    dimensions: (u32, u32),
    decode_audio: bool,
) -> DecodeOutcome {
    let registry = BackendRegistry::new(vec![Arc::new(Av1Backend)])
        .expect("software AV1 is a terminal backend");
    let mut request = DecodeRequest::new(
        VideoCodec::Av1,
        VideoContainer::WebM,
        dimensions.0,
        dimensions.1,
    );
    if decode_audio {
        request = request.with_audio(Some(VideoAudioCodec::Opus));
    }
    let decoder_source: Arc<dyn VideoSource> = source;
    let opened = registry
        .open(
            &request,
            decoder_source,
            DecodeOptions {
                decode_audio,
                ..DecodeOptions::default()
            },
        )
        .map_err(VideoError::from);
    let mut decoder = match opened {
        Ok((decoder, _)) => decoder,
        Err(error) => {
            return DecodeOutcome::Failed {
                frames: Vec::new(),
                error,
            }
        }
    };
    let mut frames = Vec::new();
    loop {
        match decoder.next_frame() {
            Ok(Some(frame)) if frames.len() < MAX_FRAMES => frames.push(FrameFact {
                pts: frame.pts,
                duration: frame.duration,
                bytes: match &frame.payload {
                    FramePayload::Yuv420Planar(planes) => {
                        planes.y.len() + planes.u.len() + planes.v.len()
                    }
                },
            }),
            Ok(Some(_)) => panic!("hostile media produced more than {MAX_FRAMES} frames"),
            Ok(None) => return DecodeOutcome::Finished(frames),
            Err(error) => return DecodeOutcome::Failed { frames, error },
        }
    }
}

fn max_frame_bytes() -> usize {
    let width = usize::try_from(limits::MAX_WIDTH).expect("width fits usize");
    let height = usize::try_from(limits::MAX_HEIGHT).expect("height fits usize");
    width * height + 2 * width.div_ceil(2) * height.div_ceil(2)
}

fn assert_bounded(evidence: &Evidence) {
    assert!(
        evidence.source.reads.load(Ordering::Relaxed) <= MAX_SOURCE_READS,
        "hostile source exceeded its {MAX_SOURCE_READS}-read limit"
    );
    assert!(
        evidence.source.bytes_read.load(Ordering::Relaxed) <= MAX_SOURCE_BYTES,
        "hostile source exceeded its {MAX_SOURCE_BYTES}-byte read limit"
    );
    assert!(
        evidence.source.largest_request.load(Ordering::Relaxed) <= limits::MAX_HEADER_BYTES,
        "a source read requested more than the stated header limit"
    );
    assert!(
        evidence.largest_allocation <= max_frame_bytes(),
        "largest calling-thread allocation was {} bytes, over the {}-byte frame limit",
        evidence.largest_allocation,
        max_frame_bytes()
    );
    match &evidence.outcome {
        DecodeOutcome::Finished(frames) | DecodeOutcome::Failed { frames, .. } => {
            assert!(frames.len() <= MAX_FRAMES);
            assert!(frames.iter().all(|frame| frame.bytes <= max_frame_bytes()));
        }
    }
    if let DecodeOutcome::Failed { error, .. } = &evidence.outcome {
        assert!(
            !error.to_string().contains(SOURCE_BUDGET_EXHAUSTED),
            "the source budget, not the media contract, ended the operation: {error}"
        );
    }
}

fn unsupported(evidence: &Evidence) -> &str {
    let DecodeOutcome::Failed {
        error: VideoError::Unsupported(message),
        ..
    } = &evidence.outcome
    else {
        panic!(
            "caller received {:?}, expected a named unsupported-media VideoError",
            evidence.outcome
        );
    };
    message
}

fn decode_error(evidence: &Evidence) -> &str {
    let DecodeOutcome::Failed {
        error: VideoError::Decode(message),
        ..
    } = &evidence.outcome
    else {
        panic!(
            "caller received {:?}, expected a named decode VideoError",
            evidence.outcome
        );
    };
    message
}

#[test]
fn hostile_dimensions_are_refused_before_proportional_allocation() {
    let bytes = ebml::hostile_dimensions(SILENT);
    let probe_refusal = run_case("dimension-probe", bytes.clone(), (10_000, 10_000), false);
    assert_bounded(&probe_refusal);
    assert_eq!(probe_refusal.source.reads.load(Ordering::Relaxed), 0);
    let message = unsupported(&probe_refusal);
    assert!(
        message.contains("10000x10000 exceeds 7680x4320"),
        "{message}"
    );

    let header_refusal = run_case("dimension-header", bytes, (64, 64), false);
    assert_bounded(&header_refusal);
    let message = unsupported(&header_refusal);
    assert!(
        message.contains("picture width is 10000 pixels") && message.contains("7680 pixels"),
        "{message}"
    );
    let claimed_plane_bytes = 10_000usize * 10_000 * 3 / 2;
    assert!(header_refusal.largest_allocation < claimed_plane_bytes);
}

#[test]
fn hostile_timestamps_remain_finite_monotonic_and_terminate() {
    use ebml::TimestampMutation::{Duplicate, NonMonotonic, OutOfRange};

    for (name, mutation) in [
        ("duplicate-timestamp", Duplicate),
        ("non-monotonic-timestamp", NonMonotonic),
        ("out-of-range-timestamp", OutOfRange),
    ] {
        let bytes = ebml::hostile_timestamp(VARIABLE_RATE, mutation);
        let evidence = run_case(name, bytes, (64, 64), false);
        assert_bounded(&evidence);
        let DecodeOutcome::Finished(frames) = &evidence.outcome else {
            panic!("{name} did not terminate cleanly: {:?}", evidence.outcome);
        };
        assert_eq!(frames.len(), 2, "{name} lost or repeated a packet");
        assert!(frames.iter().all(|frame| {
            frame.pts.is_finite() && frame.duration.is_finite() && frame.duration > 0.0
        }));
        assert!(
            frames.windows(2).all(|pair| pair[1].pts > pair[0].pts),
            "{name} escaped timeline repair: {frames:?}"
        );
        if matches!(mutation, OutOfRange) {
            assert!(frames[1].pts > 1.0, "the hostile timestamp reached decode");
        }
    }
}

#[test]
fn hostile_channel_and_stream_claims_name_their_limits() {
    let channels = ebml::hostile_audio_channels(STEREO, 9);
    let evidence = run_case("audio-channels", channels, (64, 64), true);
    assert_bounded(&evidence);
    let message = unsupported(&evidence);
    assert!(
        message.contains("audio channel count is 9 channels") && message.contains("8 channels"),
        "{message}"
    );

    let tracks = ebml::claimed_tracks(SILENT, limits::MAX_STREAMS + 1);
    let evidence = run_case("stream-count", tracks, (64, 64), false);
    assert_bounded(&evidence);
    let message = unsupported(&evidence);
    assert!(
        message.contains("stream count is 17 streams") && message.contains("16 streams"),
        "{message}"
    );
}

#[test]
fn a_corrupt_packet_ends_the_stream_with_a_named_error() {
    let evidence = run_case("damaged-packet", DAMAGED.to_vec(), (64, 64), false);
    assert_bounded(&evidence);
    let message = decode_error(&evidence);
    let DecodeOutcome::Failed { frames, .. } = &evidence.outcome else {
        unreachable!("decode_error already established the failed outcome")
    };
    assert!(
        frames.len() < 2,
        "the corrupt packet was skipped after the fixture's complete frame sequence"
    );
    let stage = message
        .split_once(':')
        .map(|(stage, _)| stage)
        .expect("packet corruption names the failed decode operation");
    assert!(
        matches!(stage, "send packet" | "resend packet" | "decode frame"),
        "unexpected corrupt-packet error stage: {message}"
    );
}

#[test]
fn packet_and_header_truncation_have_distinct_named_errors() {
    let packet = run_case("packet-truncation", TRUNCATED.to_vec(), (64, 64), false);
    assert_bounded(&packet);
    let message = decode_error(&packet);
    assert!(message.starts_with("read packet:"), "{message}");

    let header_bytes = ebml::truncate_mid_header(SILENT);
    let header = run_case("header-truncation", header_bytes, (64, 64), false);
    assert_bounded(&header);
    let message = unsupported(&header);
    assert!(
        message.contains("read WebM header") && message.contains("past its"),
        "{message}"
    );
}

#[test]
fn oversized_metadata_is_refused_from_its_declared_length() {
    let evidence = run_case(
        "oversized-metadata",
        OVERSIZED_METADATA.to_vec(),
        (64, 64),
        false,
    );
    assert_bounded(&evidence);
    let message = unsupported(&evidence);
    assert!(
        message.contains("WebM metadata size is 131181 bytes") && message.contains("65536 bytes"),
        "{message}"
    );
    assert!(
        evidence.source.largest_request.load(Ordering::Relaxed) <= 12,
        "metadata payload was requested before refusal"
    );
    assert!(
        evidence.source.bytes_read.load(Ordering::Relaxed) < 256,
        "metadata payload was read before refusal"
    );
}

#[test]
fn failed_file_open_releases_the_worker_lease_and_source() {
    let path = std::env::temp_dir().join(format!(
        "acacia-video-hostile-worker-{}.webm",
        std::process::id()
    ));
    std::fs::write(&path, ebml::truncate_mid_header(SILENT)).expect("write hostile file");
    let file = FileSource::open(&path).expect("open hostile file source");
    let weak = Arc::downgrade(&file);
    let source: Arc<dyn VideoSource> = file;
    let clip = Arc::new(VideoClip::from_test_source(
        source,
        VideoMetadata {
            frame_count: None,
            width: 64,
            height: 64,
            frame_rate: 25.0,
            duration: 0.04,
            codec: VideoCodec::Av1,
            container: VideoContainer::WebM,
            audio: None,
        },
    ));
    let decode_budget = super::budget();
    let worker_budget = Arc::clone(&decode_budget);
    let measured = bounded("worker-open", move || {
        StreamState::for_clip(clip, &worker_budget).map(drop)
    });
    let error = measured
        .output
        .expect_err("hostile source does not open a stream");
    let VideoError::Unsupported(message) = error else {
        panic!("caller received {error}, expected an unsupported-media VideoError");
    };
    assert!(message.contains("read WebM header"), "{message}");
    assert_eq!(
        decode_budget.live_decoders(),
        0,
        "no worker retains a lease"
    );
    assert!(
        weak.upgrade().is_none(),
        "no worker retains the file source"
    );
    assert!(measured.largest_allocation <= max_frame_bytes());
    std::fs::remove_file(&path).expect("remove hostile file after its handle closes");
}
