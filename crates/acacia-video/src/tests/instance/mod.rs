use super::*;
use crate::events::VideoEventKind;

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
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(entity, "intro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(entity, "outro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").token(),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "7").token(),
        VideoSurfaceId::positional(entity, 7).token(),
        "the tag is what keeps an id from colliding with the position it spells",
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro").token(),
        VideoSurfaceToken::NONE
    );
}

/// A game may store a token, so changing how one is derived breaks saved data.
/// These values are the contract; a diff here is a deliberate break, never a
/// refactor.
#[test]
fn tokens_are_the_same_values_on_every_run() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro").token().get(),
        0xf564_7eb2_33b5_416b,
    );
    assert_eq!(
        VideoSurfaceId::positional(entity, 3).token().get(),
        0x6607_d771_bad9_aca1,
    );
}

fn session() -> PlaybackSession {
    PlaybackSession::new(
        acacia_loader::Handle::new(acacia_core::AssetId::new()),
        "clip.webm".into(),
    )
}

fn generation(state: &VideoState, id: &VideoSurfaceId) -> u32 {
    state
        .snapshot(id.token())
        .expect("the surface is known")
        .generation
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
#[test]
fn forgetting_a_surface_ends_its_count() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.open(id.clone(), session());
    state.forget(&id);
    assert!(state.sessions.is_empty());
    assert_eq!(state.snapshot(id.token()), None);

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
    state.fail(&id, PlaybackError::source("boom"));
    state.sessions.remove(&id);

    let snapshot = state.snapshot(id.token()).expect("the surface is known");
    assert_eq!(snapshot.last_error, Some(PlaybackError::source("boom")));
    assert_eq!(snapshot.readiness, crate::session::Readiness::Failed);
    assert_eq!(
        snapshot.generation, 1,
        "the source that failed still counted"
    );
}

/// A `src` that will not load never produces a session at all, and that is the
/// case a game most wants to be able to poll.
#[test]
fn a_source_that_never_loaded_still_answers() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.fail(&id, PlaybackError::source("no such file"));

    let snapshot = state.snapshot(id.token()).expect("the surface is known");
    assert_eq!(
        snapshot.last_error,
        Some(PlaybackError::source("no such file"))
    );
    assert_eq!(snapshot.generation, 0, "no source ever opened");
    assert!(state.sessions.is_empty());
}

/// A new source has not failed, whatever the last one did.
#[test]
fn opening_a_new_source_clears_the_last_failure() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    state.fail(&id, PlaybackError::source("boom"));
    state.open(id.clone(), session());

    let snapshot = state.snapshot(id.token()).expect("the surface is known");
    assert_eq!(snapshot.last_error, None);
    assert_eq!(snapshot.generation, 1);
}

#[test]
fn a_token_finds_the_surface_that_answers_to_it() {
    let mut state = VideoState::new();
    let entity = Entity::new(1, 0);
    let id = VideoSurfaceId::authored(entity, "intro");
    state.open(id.clone(), session());

    assert_eq!(state.find(id.token()), Some(&id));
    assert_eq!(
        state.find(VideoSurfaceId::authored(entity, "outro").token()),
        None,
        "a token for no live surface names none"
    );
    assert_eq!(state.find(VideoSurfaceToken::NONE), None);
}

/// The point of reading them together: one call, one moment.
#[test]
fn a_snapshot_reads_a_surface_in_one_go() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(id.clone(), session());
    state.sessions.get_mut(&id).unwrap().play();
    state.sessions.get_mut(&id).unwrap().set_looping(true);

    let snapshot = state.snapshot(id.token()).expect("the surface is live");
    assert_eq!(snapshot.surface, id.token());
    assert!(snapshot.surface_is_stable);
    assert_eq!(snapshot.generation, 1);
    assert_eq!(snapshot.state, crate::session::PlaybackState::Playing);
    assert!(snapshot.looping);
    assert_eq!(snapshot.speed, 1.0);
    assert_eq!(snapshot.position, 0.0);
    assert!(!snapshot.has_audio, "an unloaded clip carries no audio");
    assert_eq!((snapshot.width, snapshot.height), (0, 0));
    assert_eq!(snapshot.selection, None, "no decoder is open yet");
    assert_eq!(snapshot.last_error, None);
    assert_eq!(state.snapshot(VideoSurfaceToken::NONE), None);
}

#[test]
fn a_positional_surface_says_its_token_will_move() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::positional(Entity::new(1, 0), 3);
    state.open(id.clone(), session());

    let snapshot = state.snapshot(id.token()).expect("the surface is live");
    assert!(!snapshot.surface_is_stable);
}
