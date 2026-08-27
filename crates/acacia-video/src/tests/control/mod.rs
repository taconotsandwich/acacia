use super::*;

use acacia_core::AssetId;
use acacia_loader::Handle;

use crate::error::PlaybackError;
use crate::session::PlaybackState;

fn state_with_surface() -> (VideoState, VideoSurfaceId) {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(
        id.clone(),
        PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into()),
    );
    (state, id)
}

#[test]
fn a_token_for_no_live_surface_resolves_to_nothing() {
    let (mut state, id) = state_with_surface();

    assert!(state.surface(id.token()).is_some());
    assert!(state
        .surface(VideoSurfaceId::authored(Entity::new(1, 0), "outro").token())
        .is_none());
    assert!(state.surface(VideoSurfaceToken::NONE).is_none());
}

/// A game binds to the name it wrote in the markup, not to a handle it has to
/// have been handed.
#[test]
fn an_element_id_names_the_same_surface_the_markup_does() {
    let (mut state, id) = state_with_surface();

    let bound = state
        .surface_by_element(Entity::new(1, 0), "intro")
        .expect("the surface is live");

    assert_eq!(bound.token(), id.token());
    assert_eq!(bound.id(), &id);
}

#[test]
fn a_surface_on_another_canvas_is_another_surface() {
    let (mut state, _) = state_with_surface();

    assert!(state
        .surface_by_element(Entity::new(2, 0), "intro")
        .is_none());
}

#[test]
fn the_transport_commands_reach_the_session() {
    let (mut state, id) = state_with_surface();
    let mut surface = state.surface(id.token()).expect("the surface is live");

    surface.play();
    assert_eq!(surface.snapshot().state, PlaybackState::Playing);

    surface.pause();
    assert_eq!(surface.snapshot().state, PlaybackState::Paused);

    surface.play();
    surface.stop();
    assert_eq!(surface.snapshot().state, PlaybackState::Stopped);

    surface.set_looping(true);
    surface.set_speed(0.5);
    let snapshot = surface.snapshot();
    assert!(snapshot.looping);
    assert_eq!(snapshot.speed, 0.5);
}

#[test]
fn a_seek_is_held_for_the_next_tick_and_the_last_one_wins() {
    let (mut state, id) = state_with_surface();
    let mut surface = state.surface(id.token()).expect("the surface is live");

    surface.seek(0.2);
    surface.seek(0.5);

    assert_eq!(state.sessions[&id].pending_seek(), Some(0.5));
    assert_eq!(
        state.sessions[&id].position(),
        0.0,
        "the clip has no duration to clamp against yet"
    );
}

/// The alternative is a result on every call that a game handles identically
/// everywhere, when the snapshot already says why the surface is not playing.
#[test]
fn commands_on_a_surface_with_no_session_are_quiet() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.fail(&id, PlaybackError::source("no such file"));

    let mut surface = state.surface(id.token()).expect("the surface is known");
    surface.play();
    surface.seek(1.0);
    surface.set_speed(2.0);

    let snapshot = surface.snapshot();
    assert_eq!(snapshot.state, PlaybackState::Stopped);
    assert_eq!(
        snapshot.last_error,
        Some(PlaybackError::source("no such file"))
    );
}
