use super::tick::Picture;
use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;

#[cfg(feature = "audio")]
mod combined_workload;

fn session() -> PlaybackSession {
    PlaybackSession::new(
        Handle::new(AssetId::new()),
        "clip.webm".into(),
        Arc::new(crate::decode::budget::DecodeBudget::for_host()),
    )
}

/// The audio slot a tick needs -- a mixer route under the `audio` feature and
/// nothing at all without it, so these tests read the same either way.
///
/// A macro rather than a function returning `AudioTick`, because without the
/// feature that alias is `()` and every call would then be passing a unit value
/// to a function, which clippy refuses and is right to.
#[cfg(feature = "audio")]
macro_rules! no_audio {
    () => {
        None
    };
}
#[cfg(not(feature = "audio"))]
macro_rules! no_audio {
    () => {
        ()
    };
}

#[test]
fn a_new_session_is_stopped_at_the_start() {
    let session = session();
    assert_eq!(session.state(), VideoPlaybackState::Stopped);
    assert_eq!(session.position(), 0.0);
    assert_eq!(session.src(), "clip.webm");
    assert_eq!(session.clock_source(), ClockSource::AudioMaster);
}

#[test]
fn a_stopped_session_does_not_advance() {
    let mut session = session();
    assert!(session.step_clock(None, 0.05, 0.3).is_empty());
    assert_eq!(session.position(), 0.0);
}

#[test]
fn reaching_the_end_stops_the_transport() {
    let mut session = session();
    session.play();
    assert_eq!(session.step_clock(None, 0.5, 0.2), vec![VideoEventKind::Ended]);
    assert_eq!(session.state(), VideoPlaybackState::Stopped);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn wrapping_a_looping_clip_leaves_the_transport_running() {
    let mut session = session();
    session.play();
    session.set_looping(true);
    assert_eq!(session.step_clock(None, 0.25, 0.2), vec![VideoEventKind::Looped]);
    assert_eq!(session.state(), VideoPlaybackState::Playing);
    assert!((session.position() - 0.05).abs() < 1e-9);
}

#[test]
fn the_session_speed_reaches_the_clock() {
    let mut session = session();
    session.play();
    session.set_speed(2.0);
    session.step_clock(None, 0.1, 0.4);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn invalid_and_subfloor_speeds_follow_the_transport_policy() {
    let mut session = session();
    session.set_speed(-2.0);
    assert_eq!(session.speed(), 0.0);
    session.set_speed(f32::NAN);
    assert_eq!(session.speed(), 0.0);
    session.set_speed(0.005);
    assert_eq!(session.speed(), MIN_PLAYBACK_SPEED);
}

#[cfg(feature = "audio")]
#[test]
fn engine_time_waits_while_cold_audio_is_priming() {
    const WEBM: &[u8] = include_bytes!("../../decode/fixtures/contracts/tiny_av1_opus.webm");

    let clip = Arc::new(VideoClip::from_bytes_internal(WEBM).expect("fixture loads"));
    let mut session = session();
    session.audio.stream =
        Some(crate::audio_stream::AudioDecodeStream::for_clip(clip, 0.0, false).expect("audio stream opens"));
    session.set_clock_source(ClockSource::EngineTime);
    session.play();

    session.step_clock(None, 0.1, 1.0);

    assert_eq!(session.position(), 0.0);
}

#[test]
fn an_audio_master_drives_the_session_clock() {
    let mut session = session();
    session.play();
    session.step_clock(Some(0.25), 10.0, 0.4);
    assert!((session.position() - 0.25).abs() < 1e-9);
}

#[test]
fn a_manual_clock_holds_the_position_against_engine_time() {
    let mut session = session();
    session.set_clock_source(ClockSource::Manual);
    session.play();
    assert!(session.step_clock(None, 0.5, 0.2).is_empty());
    assert_eq!(session.position(), 0.0);
    assert_eq!(session.state(), VideoPlaybackState::Playing);
}

#[test]
fn a_seek_is_held_until_a_tick_can_clamp_it() {
    let mut session = session();
    session.seek(0.2);
    assert_eq!(
        session.position(),
        0.0,
        "a handle that has not loaded knows no duration to clamp against"
    );
    assert_eq!(session.readiness(), VideoReadiness::Loading);
}

#[test]
fn a_seek_held_while_loading_lands_on_the_first_ready_tick() {
    const WEBM: &[u8] = include_bytes!("../../decode/fixtures/contracts/tiny_av1_opus.webm");

    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    let mut session = PlaybackSession::new(
        handle.clone(),
        "clip.webm".into(),
        Arc::new(crate::decode::budget::DecodeBudget::for_host()),
    );
    session.seek(1.0e6);
    let loading = session.tick(0.0, no_audio!());
    assert_eq!(loading.readiness, VideoReadiness::Loading);
    assert_eq!(session.position(), 0.0);
    assert_eq!(session.pending_seek(), Some(1.0e6));

    let clip = VideoClip::from_bytes_internal(WEBM).expect("fixture loads");
    let duration = clip.duration;
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));

    let ready = session.tick(0.0, no_audio!());
    assert_eq!(ready.readiness, VideoReadiness::Ready);
    assert_eq!(session.pending_seek(), None);
    assert!(
        (session.position() - duration).abs() < 1e-6,
        "expected seek to clamp to {duration}, got {}",
        session.position()
    );
}

#[test]
fn a_non_finite_seek_is_not_a_request() {
    let mut session = session();
    session.seek(f64::NAN);
    assert!(session.seek_request.is_none());
    session.apply_seek(0.1, 0.3);
    assert!((session.position() - 0.1).abs() < 1e-9);
}

#[test]
fn applying_a_seek_asks_the_decoder_to_seek_rather_than_poll() {
    let mut session = session();
    assert!(!session.stream_seek);
    session.apply_seek(0.1, 0.3);
    assert!(session.stream_seek);
}

/// Hiding a surface is not a transport command. The clock, the transport, and
/// the soundtrack are all left where they were; only the pictures stop.
#[test]
fn a_session_nobody_is_showing_still_runs_its_clock() {
    let mut session = session();
    session.play();
    session.set_picture_wanted(false);
    assert!(session.step_clock(None, 0.1, 0.3).is_empty());
    assert!((session.position() - 0.1).abs() < 1e-9);
    assert_eq!(session.state(), VideoPlaybackState::Playing);
}

/// Wanting the picture again seeks rather than polls: a poll decodes forward
/// through every frame between the picture held and the clock.
#[test]
fn wanting_the_picture_again_asks_the_decoder_to_seek() {
    let mut session = session();
    assert!(session.picture_wanted(), "a new session is being shown");
    session.set_picture_wanted(false);
    assert!(!session.stream_seek, "being hidden moves nothing");
    session.set_picture_wanted(true);
    assert!(session.stream_seek);
}

/// Told the same thing twice is not an edge. The presenter recomputes
/// visibility from scratch every frame and says so every frame, so a surface
/// that stays on screen must not seek on each of them.
#[test]
fn a_surface_that_stays_visible_does_not_seek() {
    let mut session = session();
    session.set_picture_wanted(true);
    session.set_picture_wanted(true);
    assert!(!session.stream_seek);
}

#[test]
fn pausing_a_stopped_session_leaves_it_stopped() {
    let mut session = session();
    session.pause();
    assert_eq!(session.state(), VideoPlaybackState::Stopped);
    session.play();
    session.pause();
    assert_eq!(session.state(), VideoPlaybackState::Paused);
}

#[test]
fn stopping_rewinds_to_the_start() {
    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 1.0);
    assert!(session.position() > 0.0);
    session.stop();
    assert_eq!(session.state(), VideoPlaybackState::Stopped);
    assert_eq!(session.position(), 0.0);
}

#[test]
fn a_session_without_a_decoder_presents_nothing() {
    let session = session();
    assert!(session.presented().is_none());
    assert!(session.selection().is_none());
}

#[test]
fn progress_is_zero_while_the_clip_has_no_duration() {
    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 0.0);
    assert_eq!(session.progress(), 0.0);
    assert_eq!(session.duration(), 0.0);
}

#[test]
fn a_failure_outlives_the_event_that_reported_it() {
    let mut session = session();
    assert_eq!(session.last_error(), None);

    let update = session.fail(VideoPlaybackError::source("boom"), no_audio!());
    assert_eq!(update.readiness, VideoReadiness::Failed);
    // An event is drained once, so a game polling the surface each frame would
    // never see this one. Asking the session still answers.
    drop(update);

    assert_eq!(session.last_error(), Some(&VideoPlaybackError::source("boom")));
    assert_eq!(session.state(), VideoPlaybackState::Stopped);
}

/// Transport events are the difference between the state and the state last
/// reported, so a command reports itself without the command having to
/// remember to -- and reports itself once.
#[test]
fn the_transport_reports_where_it_moved_to_and_not_where_it_stayed() {
    let mut session = session();

    session.play();
    assert_eq!(session.tick(0.0, no_audio!()).events, [VideoEventKind::Started]);
    assert!(session.tick(0.0, no_audio!()).events.is_empty());

    session.pause();
    assert_eq!(session.tick(0.0, no_audio!()).events, [VideoEventKind::Paused]);

    session.stop();
    assert_eq!(session.tick(0.0, no_audio!()).events, [VideoEventKind::Stopped]);
}

/// A play and a pause between two ticks leave the transport where it started,
/// and a report of a move that had no net effect would be a lie about a state
/// the surface was never observed in.
#[test]
fn a_move_and_a_move_back_within_one_tick_reports_nothing() {
    let mut session = session();
    session.play();
    session.stop();
    assert!(session.tick(0.0, no_audio!()).events.is_empty());
}

/// `Ended` says why the transport stopped and `Stopped` says that it did. The
/// clock raises the first and sets the state; the transport diff raises the
/// second, which is what puts them in that order.
#[test]
fn an_end_is_reported_before_the_stop_it_caused() {
    let mut session = session();
    session.play();
    let mut events = Vec::new();
    session.note_transport(&mut events);
    assert_eq!(events, [VideoEventKind::Started]);

    let mut events = session.step_clock(None, 0.5, 0.2);
    session.note_transport(&mut events);
    assert_eq!(events, [VideoEventKind::Ended, VideoEventKind::Stopped]);
}

/// Same rule, other cause: a failure stops the transport, so the failure is
/// reported and then the stop it caused.
#[test]
fn a_failure_is_reported_before_the_stop_it_caused() {
    let mut session = session();
    session.play();
    session.note_transport(&mut Vec::new());

    let mut events = session.fail(VideoPlaybackError::source("boom"), no_audio!()).events;
    session.note_transport(&mut events);
    assert_eq!(
        events,
        [
            VideoEventKind::Error(VideoPlaybackError::source("boom")),
            VideoEventKind::Stopped
        ]
    );
}

/// A frame where there was none is a picture appearing, whatever put it there.
#[test]
fn the_first_frame_is_reported_and_the_second_is_not() {
    let mut session = session();
    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert_eq!(events, [VideoEventKind::Ready]);

    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert!(events.is_empty());
}

/// Only a seek a caller asked for completes. A clip restarting from its end
/// repositions too, and a game that did not ask has no completion to hear
/// about.
#[test]
fn only_a_requested_reposition_completes() {
    let mut session = session();

    // A clip restarting from its end repositions without being asked.
    session.apply_seek(0.0, 0.3);
    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert_eq!(events, [VideoEventKind::Ready]);

    // A seek a caller asked for is the one that reports arriving.
    session.apply_seek(0.2, 0.3);
    session.announce_seek = true;
    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert_eq!(events, [VideoEventKind::SeekCompleted]);
}

/// Having no picture is only a stall once there has been one to lose. Before
/// that the surface is loading, which its own event already said, and while a
/// reposition is in flight the gap is the seek rather than a stall.
#[test]
fn nothing_to_show_is_a_stall_only_after_something_was_shown() {
    let mut session = session();
    session.play();

    let mut events = Vec::new();
    session.note_picture(Picture::settled(false), &mut events);
    assert!(events.is_empty(), "nothing has been shown yet");

    session.note_picture(Picture::settled(true), &mut Vec::new());
    session.apply_seek(0.1, 0.3);
    let mut events = Vec::new();
    session.note_picture(Picture::seeking(false), &mut events);
    assert!(events.is_empty(), "the gap is the reposition");

    session.note_picture(Picture::settled(true), &mut Vec::new());
    let mut events = Vec::new();
    session.note_picture(Picture::settled(false), &mut events);
    assert_eq!(events, [VideoEventKind::Stalled]);
}

/// A surface that is not playing and has no picture is holding, not stalling.
#[test]
fn a_stopped_surface_with_no_picture_is_not_stalling() {
    let mut session = session();
    session.play();
    session.note_picture(Picture::settled(true), &mut Vec::new());
    session.stop();

    let mut events = Vec::new();
    session.note_picture(Picture::settled(false), &mut events);
    assert!(events.is_empty());
}

/// Rate zero is a hold, not a stop. The transport stays `Playing`, so the frame
/// on screen is still the clip's rather than what a stop would have rewound to,
/// and resuming is a rate change rather than a restart.
#[test]
fn a_rate_of_zero_holds_the_position_without_leaving_playing() {
    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 1.0);
    let held = session.position();
    assert!(held > 0.0);

    session.set_speed(0.0);
    assert!(session.step_clock(None, 0.5, 1.0).is_empty());
    assert_eq!(session.position(), held);
    assert_eq!(session.state(), VideoPlaybackState::Playing);

    session.set_speed(1.0);
    session.step_clock(None, 0.1, 1.0);
    assert!(session.position() > held, "the rate was the only thing holding it");
}

/// Pausing keeps the position it paused at, so playing again continues from
/// there. That is the whole of the difference between a pause and a stop.
#[test]
fn a_30_second_suspend_resumes_from_the_held_position() {
    const RESUME_ERROR_LIMIT: f64 = 1e-9;

    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 1.0);
    let held = session.position();

    session.pause();
    assert!(session.step_clock(None, 30.0, 1.0).is_empty());
    let drift = (session.position() - held).abs();
    println!("suspend_seconds=30 position_drift={drift} threshold=0");
    assert_eq!(drift, 0.0);

    session.play();
    session.step_clock(None, 0.1, 1.0);
    let resume_error = (session.position() - (held + 0.1)).abs();
    println!("resume_advance=0.1 position_error={resume_error} threshold={RESUME_ERROR_LIMIT}");
    assert!(resume_error <= RESUME_ERROR_LIMIT);
}

/// A seek completes when its own frame is presentable. The frame held over
/// from before it is a picture to draw and not an answer, so reporting on it
/// would announce completion a position early.
#[test]
fn a_seek_completes_only_when_its_own_frame_arrives() {
    let mut session = session();
    session.note_picture(Picture::settled(true), &mut Vec::new());

    session.apply_seek(0.2, 0.3);
    session.announce_seek = true;
    let mut events = Vec::new();
    session.note_picture(Picture::seeking(true), &mut events);
    assert!(events.is_empty(), "the picture is the one from before");

    // The picture from before the seek did not cover the target, so the frame
    // that lands is a picture appearing as well as a seek arriving.
    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert_eq!(events, [VideoEventKind::Ready, VideoEventKind::SeekCompleted]);
}

/// A stall is the decoder falling behind the clock, which is a picture that no
/// longer covers it rather than no picture at all -- the stream holds its last
/// frame either way. Recovering reports itself, or a game that reacted to the
/// stall would have nothing to react to when it ended.
#[test]
fn falling_behind_the_clock_stalls_and_catching_up_recovers() {
    let mut session = session();
    session.play();
    session.note_picture(Picture::settled(true), &mut Vec::new());

    let mut events = Vec::new();
    session.note_picture(Picture::behind(), &mut events);
    assert_eq!(events, [VideoEventKind::Stalled]);

    let mut events = Vec::new();
    session.note_picture(Picture::settled(true), &mut events);
    assert_eq!(events, [VideoEventKind::Ready]);
}

/// A clip wrapping round to its start asks the decoder for a new position, so
/// the picture stops covering the clock for as long as that takes. Calling that
/// a stall would report every loop of every looping clip as a fault.
#[test]
fn a_clip_wrapping_round_is_not_a_stall() {
    let mut session = session();
    session.play();
    session.note_picture(Picture::settled(true), &mut Vec::new());

    let mut events = Vec::new();
    session.note_picture(Picture::seeking(true), &mut events);
    assert!(events.is_empty(), "the gap is the wrap");
}

#[test]
fn progress_tracks_normalized_position_over_positive_duration() {
    const WEBM: &[u8] = include_bytes!("../../decode/fixtures/contracts/tiny_av1_opus.webm");

    let clip = VideoClip::from_bytes_internal(WEBM).expect("fixture loads");
    let duration = clip.duration;
    assert!(duration > 0.0);

    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    let mut session = PlaybackSession::new(
        handle,
        "clip.webm".into(),
        Arc::new(crate::decode::budget::DecodeBudget::for_host()),
    );
    session.play();
    session.step_clock(None, duration * 0.5, duration);

    assert!(
        (session.progress() - 0.5).abs() < 1e-9,
        "expected half progress for duration {duration}, got {}",
        session.progress()
    );
}
