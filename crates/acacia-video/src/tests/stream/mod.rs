use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

use crate::decode::budget::{DecodeBudget, DecodeLease};
use crate::decode::registry::{BackendId, Selection};

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/tiny_av1_opus.webm");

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

/// A budget of its own per test, which is what `VideoState` gives each world.
/// Sharing one would make these tests depend on how many run at once.
fn budget() -> Arc<DecodeBudget> {
    Arc::new(DecodeBudget::for_host())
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
    let stream = StreamState {
        requests: Some(requests),
        responses: Some(Mutex::new(responses)),
        worker: Some(worker),
        interrupt: None,
        clip: clip(),
        current: None,
        revision: 0,
        next_sequence: 0,
        generation: 0,
        requested_clock: None,
        pending_request: None,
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

/// The response channel is what bounds decoded frames in flight. A worker
/// producing flat out fills it and then blocks inside `send`, so it can never
/// be more than `DECODED_QUEUE_CAPACITY` frames ahead of what has been taken.
/// Swap the bounded channel for an unbounded one and this fails.
#[test]
fn a_decoder_cannot_run_further_ahead_than_the_response_queue_holds() {
    let (request_tx, request_rx) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
    let (response_tx, response_rx) = mpsc::sync_channel(DECODED_QUEUE_CAPACITY);
    let produced = Arc::new(AtomicUsize::new(0));
    let worker_produced = Arc::clone(&produced);
    let worker = std::thread::spawn(move || {
        // Produce unasked: what bounds a decoder is the queue it publishes
        // into, not the request that ordinarily precedes each frame. The run
        // is finite so a broken bound overshoots rather than hanging.
        for sequence in 1..=(DECODED_QUEUE_CAPACITY as u64 + 64) {
            let sent = response_tx.send(DecodeResponse {
                sequence,
                generation: 0,
                update: Ok(DecodeUpdate::Replace(frame(sequence as f64 * 0.04))),
            });
            if sent.is_err() {
                break;
            }
            worker_produced.fetch_add(1, Ordering::SeqCst);
        }
        drop(request_rx);
    });
    let (mut stream, _lease) = stream_with_worker(request_tx, response_rx, worker);

    let deadline = Instant::now() + Duration::from_secs(5);
    while produced.load(Ordering::SeqCst) < DECODED_QUEUE_CAPACITY {
        assert!(Instant::now() < deadline, "decoder worker timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        produced.load(Ordering::SeqCst),
        DECODED_QUEUE_CAPACITY,
        "nothing has been taken, so a full queue is all the decoder can have made",
    );

    // Take exactly one. Advancing by exactly one is what says the worker was
    // blocked on the queue rather than merely slow.
    take_one_response(&mut stream);
    while produced.load(Ordering::SeqCst) < DECODED_QUEUE_CAPACITY + 1 {
        assert!(Instant::now() < deadline, "decoder worker did not resume");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        produced.load(Ordering::SeqCst),
        DECODED_QUEUE_CAPACITY + 1,
        "one frame taken buys the decoder exactly one more",
    );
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
/// there is whatever was on screen. A stream seeked to the end before anything
/// decoded therefore shows nothing, which is the same rule rather than an
/// exception to it.
#[test]
fn seeking_past_the_picture_before_anything_decoded_shows_nothing() {
    let clip = clip();
    let duration = clip.duration;
    let mut stream = StreamState::for_clip(clip, &budget()).expect("stream opens");

    assert!(stream
        .frame_at_blocking(duration)
        .expect("decode")
        .is_none());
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
