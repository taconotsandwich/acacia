use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

use crate::decode::budget::{DecodeBudget, DecodeLease};
use crate::decode::registry::{BackendId, Selection};

mod robustness;
mod stress_soak;

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/stereo_audio.webm");

fn clip() -> Arc<VideoClip> {
    Arc::new(VideoClip::from_bytes(WEBM).expect("clip loads"))
}

/// One black pixel: a 1x1 frame still carries a full 2x2 chroma block.
fn frame(pts: f64) -> VideoFrame {
    VideoFrame {
        payload: crate::decode::FramePayload::Yuv420Planar(crate::decode::Yuv420Planes {
            y: vec![16],
            u: vec![128],
            v: vec![128],
            y_stride: 1,
            uv_stride: 1,
        }),
        width: 1,
        height: 1,
        color: crate::decode::FrameColor {
            matrix: crate::decode::ColorMatrix::Bt709,
            range: crate::decode::ColorRange::Limited,
            ..Default::default()
        },
        geometry: crate::decode::DisplayGeometry::default(),
        pts,
        duration: 0.04,
    }
}

struct UnknownDurationDecoder {
    produced: bool,
}

impl VideoDecoder for UnknownDurationDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        if self.produced {
            return Ok(None);
        }
        self.produced = true;
        Ok(Some(frame(0.0)))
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
        0.0
    }

    fn frame_count(&self) -> Option<usize> {
        None
    }

    fn audio_metadata(&self) -> Option<crate::VideoAudioMetadata> {
        None
    }

    fn codec(&self) -> crate::VideoCodec {
        crate::VideoCodec::Av1
    }

    fn container(&self) -> crate::VideoContainer {
        crate::VideoContainer::WebM
    }
}

#[test]
fn an_unknown_duration_still_decodes_the_first_frame() {
    let mut position = DecoderPosition {
        decoder: Box::new(UnknownDurationDecoder { produced: false }),
        current: None,
    };

    assert!(matches!(
        position.frame_at(0.0, false),
        Ok(DecodeUpdate::Replace(_))
    ));
}

/// A budget of its own per test, which is what `VideoState` gives each world.
/// Sharing one would make these tests depend on how many run at once.
fn budget() -> Arc<DecodeBudget> {
    Arc::new(DecodeBudget::for_host())
}

// Only the audio-gated combined workload drives a stream over its own decoder.
#[cfg(feature = "audio")]
pub(crate) fn stream_over_decoder(
    clip: Arc<VideoClip>,
    budget: &Arc<DecodeBudget>,
    decoder: Box<dyn VideoDecoder>,
) -> StreamState {
    StreamState::over_decoder(
        clip,
        budget.reserve().expect("test decoder lease"),
        decoder,
        Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    )
    .expect("test decoder worker")
}

/// A stream over a hand-built worker, plus the budget room it stands for.
///
/// A real stream hands its lease to the worker, so the room lasts as long as
/// the threads it paid for. These workers are built by the test rather than by
/// `for_clip`, so the lease is returned instead and the test holds it: taking a
/// real reservation is what keeps the test honest about what a stream costs.
fn stream_with_worker(
    requests: mpsc::SyncSender<FrameRequest>,
    responses: mpsc::Receiver<DecodeResponse>,
    worker: JoinHandle<()>,
) -> (StreamState, DecodeLease) {
    let lease = budget().reserve().expect("budget room for a test stream");
    // Hand-built workers have no decoder destructor to wait for.
    let (finished_tx, finished_rx) = mpsc::channel();
    drop(finished_tx);
    let stream = StreamState {
        requests: Some(requests),
        responses: Some(Mutex::new(responses)),
        finished: Mutex::new(finished_rx),
        worker: Some(worker),
        interrupt: None,
        clip: clip(),
        current: None,
        revision: 0,
        next_sequence: 0,
        generation: 0,
        requested_clock: None,
        pending_request: None,
        completed_sequence: Arc::new(AtomicU64::new(0)),
        settled: true,
        // A hand-built stream bypasses the registry, so it names the backend
        // the fixture would have reached.
        selection: Selection {
            chosen: BackendId::Av1Software,
            declined: Vec::new(),
        },
    };
    (stream, lease)
}

/// Take one response without applying it. The bound this pins is on frames in
/// flight, so what matters is that one leaves the queue, not what the stream
/// does with it.
fn take_one_response(stream: &mut StreamState) {
    stream
        .responses
        .as_mut()
        .expect("live stream owns a response receiver")
        .get_mut()
        .expect("stream response mutex is never poisoned")
        .recv()
        .expect("a queued response");
}

/// Wait for every decode lease this test took to come back.
fn wait_for_budget(budget: &DecodeBudget) {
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

struct SaturationDecoder {
    decode_attempts: Arc<AtomicUsize>,
    /// Presentation time the next frame carries.
    ///
    /// A seek moves it, so a decoder positioned at the clock a request asked
    /// for hands back one frame that already covers that clock. Standing still
    /// instead would leave the worker advancing for ever towards a clock its
    /// pictures never reach.
    next_pts: f64,
}

impl VideoDecoder for SaturationDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        self.decode_attempts.fetch_add(1, Ordering::SeqCst);
        let frame = frame(self.next_pts);
        self.next_pts += frame.duration;
        Ok(Some(frame))
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        self.next_pts = time;
        Ok(())
    }

    fn dimensions(&self) -> (u32, u32) {
        (1, 1)
    }

    fn frame_rate(&self) -> f32 {
        25.0
    }

    fn duration(&self) -> f64 {
        10.0
    }

    fn frame_count(&self) -> Option<usize> {
        Some(250)
    }

    fn audio_metadata(&self) -> Option<crate::VideoAudioMetadata> {
        None
    }

    fn codec(&self) -> crate::VideoCodec {
        crate::VideoCodec::Av1
    }

    fn container(&self) -> crate::VideoContainer {
        crate::VideoContainer::WebM
    }
}

/// The response channel is what bounds decoded frames in flight. A worker
/// driven through the production stream wiring fills it and then blocks inside
/// `send`. Two responses complete and one decode may be waiting to publish;
/// changing the production channel to an unbounded one makes both counts run.
#[test]
fn saturated_consumer_blocks_after_2_responses_from_512_requests() {
    const FRAME_ATTEMPTS: u64 = 512;
    let decode_attempts = Arc::new(AtomicUsize::new(0));
    let decode_budget = budget();
    let lease = decode_budget
        .reserve()
        .expect("budget room for saturation decoder");
    let decoder = SaturationDecoder {
        decode_attempts: Arc::clone(&decode_attempts),
        next_pts: 0.0,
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
    .expect("saturation worker starts");
    let request_tx = stream
        .requests
        .as_ref()
        .expect("live stream owns a request sender")
        .clone();
    let stop = Arc::new(AtomicBool::new(false));
    let producer_stop = Arc::clone(&stop);
    let producer = std::thread::spawn(move || {
        for sequence in 1..=FRAME_ATTEMPTS {
            if producer_stop.load(Ordering::Acquire) {
                break;
            }
            if request_tx
                .send(FrameRequest {
                    sequence,
                    generation: 0,
                    clock: sequence as f64 * 0.04,
                    seek: true,
                })
                .is_err()
            {
                break;
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let completed = stream.completed_sequence.load(Ordering::Acquire);
        let attempted = decode_attempts.load(Ordering::SeqCst);
        if completed >= DECODED_QUEUE_CAPACITY as u64 && attempted > DECODED_QUEUE_CAPACITY {
            break;
        }
        assert!(Instant::now() < deadline, "decoder worker timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(20));
    let produced_before_drain = stream.completed_sequence.load(Ordering::Acquire) as usize;
    let attempted_before_drain = decode_attempts.load(Ordering::SeqCst);
    assert_eq!(
        produced_before_drain, DECODED_QUEUE_CAPACITY,
        "nothing has been taken, so a full queue is all the worker can publish",
    );
    assert_eq!(
        attempted_before_drain,
        DECODED_QUEUE_CAPACITY + 1,
        "one decoder call may block while publishing into the full queue",
    );

    // Taking one response releases the blocked send, after which exactly one
    // further decode can start and block on the full production queue.
    take_one_response(&mut stream);
    loop {
        let completed = stream.completed_sequence.load(Ordering::Acquire);
        let attempted = decode_attempts.load(Ordering::SeqCst);
        if completed > DECODED_QUEUE_CAPACITY as u64 && attempted > DECODED_QUEUE_CAPACITY + 1 {
            break;
        }
        assert!(Instant::now() < deadline, "decoder worker did not resume");
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(20));
    let produced_after_one_drain = stream.completed_sequence.load(Ordering::Acquire) as usize;
    let attempted_after_one_drain = decode_attempts.load(Ordering::SeqCst);
    assert_eq!(
        produced_after_one_drain,
        DECODED_QUEUE_CAPACITY + 1,
        "one frame taken buys the worker exactly one more published response",
    );
    assert_eq!(
        attempted_after_one_drain,
        DECODED_QUEUE_CAPACITY + 2,
        "one frame taken buys the decoder exactly one more call",
    );
    println!(
        "saturated_queue requested={FRAME_ATTEMPTS} produced_before_drain={produced_before_drain} threshold={DECODED_QUEUE_CAPACITY} attempted_before_drain={attempted_before_drain} threshold={} produced_after_one_drain={produced_after_one_drain} threshold_after_one_drain={} attempted_after_one_drain={attempted_after_one_drain} attempt_threshold_after_one_drain={}",
        DECODED_QUEUE_CAPACITY + 1,
        DECODED_QUEUE_CAPACITY + 1,
        DECODED_QUEUE_CAPACITY + 2,
    );

    stop.store(true, Ordering::Release);
    drop(stream);
    producer.join().expect("request producer stops");
    wait_for_budget(&decode_budget);
}

#[test]
fn asynchronous_worker_publishes_frames() {
    let mut stream = StreamState::for_clip(clip(), &budget()).expect("stream opens");

    stream.poll_frame(0.0).expect("request frame");
    assert!(
        stream.current().is_none(),
        "requesting never waits for decode"
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while stream.current().is_none() {
        stream.drain_responses().expect("poll responses");
        assert!(Instant::now() < deadline, "decoder worker timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(stream.revision() > 0);
}

#[test]
fn saturated_request_queue_keeps_latest_clock() {
    let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
    let (_response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
    let gate = Arc::new(std::sync::Barrier::new(2));
    let worker_gate = gate.clone();
    let worker = std::thread::spawn(move || {
        worker_gate.wait();
        for _ in request_rx {}
    });
    let (mut stream, _lease) = stream_with_worker(request_tx, response_rx, worker);

    stream.poll_frame(0.0).expect("first request");
    stream.poll_frame(0.1).expect("queued request");
    stream.poll_frame(0.2).expect("replace queued request");

    let pending = stream
        .pending_request
        .expect("latest request remains pending");
    assert_eq!(pending.sequence, 3);
    assert_eq!(pending.clock, 0.2);
    gate.wait();
}

#[test]
fn stale_seek_generation_cannot_replace_current_frame() {
    let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
    let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
    let worker = std::thread::spawn(move || for _ in request_rx {});
    let (mut stream, _lease) = stream_with_worker(request_tx, response_rx, worker);

    let sequence = stream.seek_frame(0.2).expect("seek request");
    response_tx
        .send(DecodeResponse {
            sequence: sequence.saturating_sub(1),
            generation: stream.generation.saturating_sub(1),
            update: Ok(DecodeUpdate::Replace(frame(0.0))),
        })
        .expect("stale response");
    stream.drain_responses().expect("drain stale response");
    assert!(stream.current().is_none());

    response_tx
        .send(DecodeResponse {
            sequence,
            generation: stream.generation,
            update: Ok(DecodeUpdate::Replace(frame(0.2))),
        })
        .expect("current response");
    stream.drain_responses().expect("drain current response");
    assert_eq!(stream.current().expect("current frame").pts, 0.2);
    drop(response_tx);
}

#[test]
fn drop_unblocks_and_joins_saturated_worker() {
    let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
    let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
    let (saturated_tx, saturated_rx) = mpsc::sync_channel(1);
    let finished = Arc::new(AtomicBool::new(false));
    let worker_finished = finished.clone();
    let worker = std::thread::spawn(move || {
        drop(request_rx);
        for sequence in 0..DECODED_QUEUE_CAPACITY {
            response_tx
                .send(DecodeResponse {
                    sequence: sequence as u64,
                    generation: 0,
                    update: Ok(DecodeUpdate::Unchanged),
                })
                .expect("fill response queue");
        }
        saturated_tx.send(()).expect("report saturation");
        response_tx
            .send(DecodeResponse {
                sequence: DECODED_QUEUE_CAPACITY as u64,
                generation: 0,
                update: Ok(DecodeUpdate::Unchanged),
            })
            .expect("teardown drains the response queue");
        worker_finished.store(true, Ordering::Release);
    });
    let (stream, _lease) = stream_with_worker(request_tx, response_rx, worker);
    saturated_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker saturates queue");

    let (dropped_tx, dropped_rx) = mpsc::sync_channel(1);
    let dropper = std::thread::spawn(move || {
        drop(stream);
        dropped_tx.send(()).expect("report stream drop");
    });
    dropped_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("stream drop joins worker");
    dropper.join().expect("dropper exits");
    assert!(finished.load(Ordering::Acquire));
}

#[test]
fn streams_to_clock_and_reseeks_backward() {
    let mut stream = StreamState::for_clip(clip(), &budget()).expect("stream opens");

    let first = stream
        .frame_at_blocking(0.0)
        .expect("decode")
        .expect("first frame");
    let first_pts = first.pts;
    let first_revision = stream.revision();

    let mut advanced = false;
    for step in 1..=20 {
        if let Some(frame) = stream
            .frame_at_blocking(f64::from(step) * 0.02)
            .expect("decode")
        {
            advanced |= frame.pts > first_pts + 1e-6;
        }
    }
    assert!(advanced, "clock advances decoded frames");
    assert!(stream.revision() > first_revision);

    let restart = stream
        .frame_at_blocking(0.0)
        .expect("reseek")
        .expect("first frame again");
    assert!((restart.pts - first_pts).abs() < 1e-6);
}

/// A seek keeps whatever is on screen until its own frame lands. Decoding
/// forward from a keyframe takes as long as it takes, and a surface being
/// scrubbed showing the old position beats one showing nothing.
#[test]
fn a_seek_holds_the_previous_picture_until_its_own_frame_lands() {
    let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
    let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
    let worker = std::thread::spawn(move || for _ in request_rx {});
    let (mut stream, _lease) = stream_with_worker(request_tx, response_rx, worker);

    let sequence = stream.poll_frame(0.0).expect("first request");
    response_tx
        .send(DecodeResponse {
            sequence,
            generation: stream.generation,
            update: Ok(DecodeUpdate::Replace(frame(0.0))),
        })
        .expect("first frame");
    stream.drain_responses().expect("drain");
    assert!(
        stream.settled(),
        "nothing was asked for that has not arrived"
    );

    let sequence = stream.seek_frame(0.2).expect("seek request");
    assert_eq!(
        stream.current().expect("the picture survives the seek").pts,
        0.0
    );
    assert!(!stream.settled(), "the frame is from before the seek");

    response_tx
        .send(DecodeResponse {
            sequence,
            generation: stream.generation,
            update: Ok(DecodeUpdate::Replace(frame(0.2))),
        })
        .expect("frame at the target");
    stream.drain_responses().expect("drain");
    assert_eq!(stream.current().expect("frame at the target").pts, 0.2);
    assert!(stream.settled());
    drop(response_tx);
}

/// Seeking to exactly the clip's length holds the last frame rather than
/// running off the end into no picture. The clock clamps into the clip, so this
/// is a position a transport can actually reach -- and this fixture's
/// soundtrack outlasts its picture, so the target is past every frame there is.
#[test]
fn a_seek_to_exactly_the_duration_holds_the_last_frame() {
    let clip = clip();
    let duration = clip.duration;
    let mut stream = StreamState::for_clip(clip, &budget()).expect("stream opens");
    let first = stream
        .frame_at_blocking(0.0)
        .expect("decode")
        .expect("first frame")
        .pts;

    let last = stream
        .frame_at_blocking(duration)
        .expect("decode")
        .expect("the last frame stands at the end of the clip");
    assert!(
        last.pts > first,
        "the clip played forward: {} is not past {first}",
        last.pts
    );
    assert!(
        last.pts + last.duration >= duration - 1.5e-2,
        "frame at {} lasting {} is not the last of a {duration}s clip",
        last.pts,
        last.duration
    );
}

/// A position past the last frame has no picture of its own, so what stands
/// there is whatever was on screen. A stream advanced to the end before
/// anything decoded therefore shows nothing, while an explicit seek still
/// uses the backend's clamped endpoint contract.
#[test]
fn seeking_past_the_picture_before_anything_decoded_shows_nothing() {
    let clip = clip();
    let duration = clip.duration;
    let mut stream = StreamState::for_clip(clip, &budget()).expect("stream opens");

    assert!(
        stream
            .frame_at_blocking(duration)
            .expect("decode")
            .is_none()
    );
}

/// The budget is a bound, not an intention: a world that has opened its share
/// of decoders is refused the next one rather than quietly oversubscribing.
#[test]
fn a_world_that_is_already_decoding_its_share_refuses_another_surface() {
    let budget = budget();
    let mut streams = Vec::new();
    for _ in 0..DecodeBudget::MAX_DECODERS {
        streams.push(StreamState::for_clip(clip(), &budget).expect("room under the cap"));
    }
    let Err(refused) = StreamState::for_clip(clip(), &budget) else {
        panic!("a stream opened one past the cap");
    };
    assert!(matches!(refused, VideoError::Capacity(_)), "{refused:?}");
    assert!(
        refused.category().is_retryable(),
        "another surface stopping is what frees the room"
    );

    // Dropping a responsive stream joins its worker, which returns the room.
    streams.pop();
    StreamState::for_clip(clip(), &budget).expect("the room came back with the stream");
}

include!("shutdown.rs");
