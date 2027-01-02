use super::*;
use crate::events::VideoEventKind;
use acacia_core::engine::EntityBits;

#[test]
fn an_authored_identity_ignores_where_the_element_sits() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "intro"),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "outro"),
    );
    assert!(VideoSurfaceId::authored(entity, "intro").is_stable());
}

#[test]
fn a_positional_identity_moves_with_the_index() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 3),
    );
    assert_ne!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 4),
    );
    assert!(!VideoSurfaceId::positional(entity, 3).is_stable());
}

#[test]
fn the_two_identity_kinds_never_collide() {
    let entity = Entity::new(1, 0);
    assert_ne!(
        VideoSurfaceId::authored(entity, "7"),
        VideoSurfaceId::positional(entity, 7),
    );
}

#[test]
fn surfaces_on_different_canvases_stay_distinct() {
    assert_ne!(
        VideoSurfaceId::authored(Entity::new(1, 0), "intro"),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro"),
    );
    assert_eq!(
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").entity(),
        Entity::new(2, 0),
    );
}

#[test]
fn a_token_names_exactly_what_the_identity_names() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro").surface(),
        VideoSurfaceId::authored(entity, "intro").surface(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").surface(),
        VideoSurfaceId::authored(entity, "outro").surface(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").surface(),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").surface(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "7").surface(),
        VideoSurfaceId::positional(entity, 7).surface(),
        "the tag is what keeps an id from colliding with the position it spells",
    );
    assert_ne!(VideoSurfaceId::authored(entity, "intro").surface(), VideoSurface::NONE);
}

/// A game may store a token, so changing how one is derived breaks saved data.
/// These values are the contract; a diff here is a deliberate break, never a
/// refactor.
#[test]
fn tokens_are_the_same_values_on_every_run() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro").surface().value(),
        0xf564_7eb2_33b5_416b,
    );
    assert_eq!(
        VideoSurfaceId::positional(entity, 3).surface().value(),
        0x6607_d771_bad9_aca1,
    );
}

fn session() -> PlaybackSession {
    PlaybackSession::new(
        acacia_loader::Handle::new(acacia_core::AssetId::new()),
        "clip.webm".into(),
        std::sync::Arc::new(crate::decode::budget::DecodeBudget::for_host()),
    )
}

fn generation(state: &VideoState, id: &VideoSurfaceId) -> u32 {
    state.snapshot(id.surface()).expect("the surface is known").generation
}

/// A source change replaces the session, so a count kept inside one would
/// restart at every change and tell a game nothing.
#[test]
fn a_surface_keeps_counting_its_sources_across_a_replacement() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.open(id.clone(), session());
    assert_eq!(generation(&state, &id), 1);

    state.sessions.remove(&id);
    state.open(id.clone(), session());
    assert_eq!(
        generation(&state, &id),
        2,
        "the second clip on one surface is its second source"
    );
}

/// An event drained a frame late is otherwise indistinguishable from one about
/// the clip that replaced it, so the number the surface is already counting is
/// stamped on every event rather than left for a reader to guess.
#[test]
fn an_event_carries_the_source_it_is_about() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.open(id.clone(), session());
    state.raise(&id, VideoEventKind::Started);
    state.sessions.remove(&id);
    state.open(id.clone(), session());
    state.raise(&id, VideoEventKind::SourceLoading);

    let stamped: Vec<u32> = state.events.iter().map(|event| event.generation).collect();
    assert_eq!(stamped, vec![1, 2]);
}

/// A surface the document answers nothing for still has events worth raising --
/// a source that failed to load never opened one. Zero names no source rather
/// than the first.
#[test]
fn an_event_about_no_source_is_stamped_zero() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.raise(&id, VideoEventKind::SourceLoading);
    assert_eq!(state.events.iter().next().expect("event").generation, 0);
}

/// The count belongs to the surface, so it ends when the surface does rather
/// than growing for every element the document ever held.
#[cfg(feature = "ui")]
#[test]
fn forgetting_a_surface_ends_its_count() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.open(id.clone(), session());
    state.forget(&id);
    assert!(state.sessions.is_empty());
    assert_eq!(state.snapshot(id.surface()), None);

    state.open(id.clone(), session());
    assert_eq!(generation(&state, &id), 1);
}

/// The presenter tears a failed session down in the same frame it failed, so
/// the surface has to be what remembers.
#[test]
fn a_failure_survives_the_session_that_carried_it() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.open(id.clone(), session());
    state.fail(&id, VideoPlaybackError::source("boom"));
    state.sessions.remove(&id);

    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    assert_eq!(snapshot.error, Some(VideoPlaybackError::source("boom")));
    assert_eq!(snapshot.readiness, crate::session::VideoReadiness::Failed);
    assert_eq!(snapshot.generation, 1, "the source that failed still counted");
}

/// A `src` that will not load never produces a session at all, and that is the
/// case a game most wants to be able to poll.
#[test]
fn a_source_that_never_loaded_still_answers() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.fail(&id, VideoPlaybackError::source("no such file"));

    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    assert_eq!(snapshot.error, Some(VideoPlaybackError::source("no such file")));
    assert_eq!(snapshot.generation, 0, "no source ever opened");
    assert!(state.sessions.is_empty());
}

/// The upload runs once per frame, so a device that refuses one frame refuses
/// sixty a second. `Error` deliberately does not collapse, and the queue evicts
/// non-errors first, so reporting each attempt would empty the queue of exactly
/// the events it exists to keep.
#[cfg(feature = "ui")]
#[test]
fn a_refused_frame_is_reported_once_however_often_it_is_refused() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());

    for _ in 0..3 {
        state.record_presentation(&id, Err(crate::error::VideoPresentationError::FrameRefused));
    }

    let errors = state
        .events
        .iter()
        .filter(|event| matches!(event.kind, VideoEventKind::Error))
        .count();
    assert_eq!(errors, 1, "one failure, one event");
}

/// The session is alive and healthy -- it decoded the frame -- so the failure
/// has to be readable from a surface that still has one. The session's own
/// `last_error` cannot carry it: nothing failed there.
#[cfg(feature = "ui")]
#[test]
fn a_refused_frame_is_readable_while_the_clip_is_still_playing() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());

    state.record_presentation(&id, Err(crate::error::VideoPresentationError::FrameRefused));

    assert!(state.sessions.contains_key(&id), "nothing was torn down");
    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    let error = snapshot.error.expect("the failure is readable");
    assert_eq!(error.category(), crate::error::VideoErrorCategory::Presentation);
    assert!(error.is_retryable(), "the next frame's upload tries again");
    assert_eq!(error.backend_internal(), None);
}

/// Clearing it silently would leave a game that reacted to the failure with
/// nothing to react to when it ended.
#[cfg(feature = "ui")]
#[test]
fn a_frame_reaching_the_gpu_ends_the_failure_and_says_so() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());

    state.record_presentation(&id, Err(crate::error::VideoPresentationError::FrameRefused));
    state.record_presentation(&id, Ok(()));

    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    assert_eq!(snapshot.error, None);
    assert_eq!(
        state.events.iter().last().map(|event| &event.kind),
        Some(&VideoEventKind::Ready),
    );

    let before = state.events.len();
    state.record_presentation(&id, Ok(()));
    assert_eq!(
        state.events.len(),
        before,
        "a surface that was never failing has recovered from nothing"
    );
}

/// A frame going up says nothing about a source that would not load or a
/// bitstream a decoder rejected, so it must not answer for either.
#[cfg(feature = "ui")]
#[test]
fn a_frame_reaching_the_gpu_leaves_every_other_failure_alone() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.fail(&id, VideoPlaybackError::source("no such file"));
    state.record_presentation(&id, Ok(()));

    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    assert_eq!(snapshot.error, Some(VideoPlaybackError::source("no such file")));
    assert_eq!(snapshot.readiness, crate::session::VideoReadiness::Failed);
}

/// A new source has not failed, whatever the last one did.
#[test]
fn opening_a_new_source_clears_the_last_failure() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.fail(&id, VideoPlaybackError::source("boom"));
    state.open(id.clone(), session());

    let snapshot = state.snapshot(id.surface()).expect("the surface is known");
    assert_eq!(snapshot.error, None);
    assert_eq!(snapshot.generation, 1);
}

#[test]
fn a_token_finds_the_surface_that_answers_to_it() {
    let mut state = VideoState::new();
    let entity = Entity::new(1, 0);
    let id = VideoSurfaceId::authored(entity, "intro");
    state.open(id.clone(), session());

    assert_eq!(state.find(id.surface()), Some(&id));
    assert_eq!(
        state.find(VideoSurfaceId::authored(entity, "outro").surface()),
        None,
        "a token for no live surface names none"
    );
    assert_eq!(state.find(VideoSurface::NONE), None);
}

/// The point of reading them together: one call, one moment.
#[test]
fn a_snapshot_reads_a_surface_in_one_go() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());
    state.sessions.get_mut(&id).unwrap().play();
    state.sessions.get_mut(&id).unwrap().set_looping(true);

    let snapshot = state.snapshot(id.surface()).expect("the surface is live");
    assert_eq!(snapshot.surface, id.surface());
    assert!(snapshot.surface_is_stable);
    assert_eq!(snapshot.generation, 1);
    assert_eq!(snapshot.state, crate::session::VideoPlaybackState::Playing);
    assert!(snapshot.is_looping);
    assert_eq!(snapshot.speed, 1.0);
    assert_eq!(snapshot.position, 0.0);
    assert!(!snapshot.has_audio, "an unloaded clip carries no audio");
    assert_eq!((snapshot.width, snapshot.height), (0, 0));
    assert_eq!(snapshot.selection, None, "no decoder is open yet");
    assert_eq!(snapshot.error, None);
    assert_eq!(state.snapshot(VideoSurface::NONE), None);
}

#[cfg(feature = "audio")]
#[test]
fn a_snapshot_surfaces_cumulative_audio_underruns() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());
    state
        .sessions
        .get_mut(&id)
        .expect("session")
        .audio
        .retired_underrun_frames = 37;

    assert_eq!(
        state
            .snapshot(id.surface())
            .expect("the surface is live")
            .audio_underrun_frames,
        37
    );
}

#[test]
fn a_positional_surface_says_its_token_will_move() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::positional(Entity::new(1, 0), 3);
    state.open(id.clone(), session());

    let snapshot = state.snapshot(id.surface()).expect("the surface is live");
    assert!(!snapshot.surface_is_stable);
}
