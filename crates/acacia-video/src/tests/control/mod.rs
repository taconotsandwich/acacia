use super::*;
use acacia_audio::engine::RawId as _;

use acacia_core::{AssetId, Entity};
use acacia_loader::Handle;

use crate::error::VideoPlaybackError;
use crate::session::{VideoPlaybackState, VideoReadiness};

fn state_with_surface() -> (VideoState, VideoSurfaceId) {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.open(
        id.clone(),
        PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into(), state.budget()),
    );
    (state, id)
}

#[test]
fn a_token_for_no_live_surface_resolves_to_nothing() {
    let (mut state, id) = state_with_surface();

    assert!(state.surface(id.token()).is_some());
    assert!(
        state
            .surface(VideoSurfaceId::authored(Entity::new(1, 0), "outro").token())
            .is_none()
    );
    assert!(state.surface(VideoSurfaceToken::NONE).is_none());
}

/// The element presenting a surface is how a script finds it, and an element
/// presenting none finds nothing.
#[test]
fn the_element_presenting_a_surface_finds_it() {
    let (mut state, id) = state_with_surface();
    let element = Entity::new(5, 0);
    assert_eq!(crate::engine::video_surface_of_element(&state, element), None);

    state.observe(&id, element);

    assert_eq!(
        crate::engine::video_surface_of_element(&state, element),
        Some(id.token())
    );
    assert_eq!(crate::engine::video_surface_of_element(&state, Entity::new(6, 0)), None);
}

/// A reload mounts a new element for the same surface, and the surface answers
/// to the element presenting it now rather than the one that is gone.
#[test]
fn a_surface_follows_the_element_presenting_it_now() {
    let (mut state, id) = state_with_surface();
    state.observe(&id, Entity::new(5, 0));
    state.observe(&id, Entity::new(9, 0));

    assert_eq!(
        crate::engine::video_surface_of_element(&state, Entity::new(9, 0)),
        Some(id.token())
    );
    assert_eq!(crate::engine::video_surface_of_element(&state, Entity::new(5, 0)), None);
}

/// An element whose markup now names another surface presents only that one,
/// even while the surface it named before has not been forgotten yet.
#[test]
fn an_element_presents_only_the_surface_it_names_now() {
    let (mut state, id) = state_with_surface();
    let other = VideoSurfaceId::authored(Entity::new(1, 0), "outro");
    let element = Entity::new(5, 0);
    state.observe(&id, element);
    state.observe(&other, element);

    assert_eq!(
        crate::engine::video_surface_of_element(&state, element),
        Some(other.token())
    );
}

#[test]
fn the_transport_commands_reach_the_session() {
    let (mut state, id) = state_with_surface();
    let mut surface = state.surface(id.token()).expect("the surface is live");

    surface.play();
    assert_eq!(surface.get_snapshot().state, VideoPlaybackState::Playing);

    surface.pause();
    assert_eq!(surface.get_snapshot().state, VideoPlaybackState::Paused);

    surface.play();
    surface.stop();
    assert_eq!(surface.get_snapshot().state, VideoPlaybackState::Stopped);

    surface.set_looping(true);
    surface.set_speed(0.5);
    let snapshot = surface.get_snapshot();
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
    state.fail(&id, VideoPlaybackError::source("no such file"));

    let mut surface = state.surface(id.token()).expect("the surface is known");
    surface.play();
    surface.seek(1.0);
    surface.set_speed(2.0);

    let snapshot = surface.get_snapshot();
    assert_eq!(snapshot.state, VideoPlaybackState::Stopped);
    assert_eq!(snapshot.last_error, Some(VideoPlaybackError::source("no such file")));
}

/// The element existing is what makes the surface exist. A `<video>` with no
/// source yet is the case a game most wants to address, since handing it one is
/// the whole point.
#[test]
fn a_surface_with_no_source_yet_is_still_addressable() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    assert!(state.surface(id.token()).is_none());

    state.observe(&id, Entity::new(5, 0));
    let mut bound = state.surface(id.token()).expect("the document holds it");
    let clip = acacia_core::AssetRef::new(acacia_core::AssetId::new());
    bound.set_source(clip);

    let snapshot = bound.get_snapshot();
    assert_eq!(snapshot.generation, 0);
    assert_eq!(snapshot.readiness, VideoReadiness::Loading);
    assert!(snapshot.last_error.is_none());
    assert_eq!(state.source_request(&id), Some(&SourceRequest::Set(clip)));
}

#[test]
fn a_cleared_source_is_recorded_rather_than_forgotten() {
    let (mut state, id) = state_with_surface();

    state.surface(id.token()).expect("live").clear_source();

    assert_eq!(state.source_request(&id), Some(&SourceRequest::Clear));
    assert!(
        state.snapshot(id.token()).is_some(),
        "clearing the picture does not end the surface"
    );
}

/// They belong to the surface, so unlike the transport they apply to one that
/// has no clip on it -- which is the state a game configuring a surface up
/// front is in.
#[test]
fn the_audio_settings_apply_to_a_surface_with_no_session() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.observe(&id, Entity::new(5, 0));

    let mut surface = state.surface(id.token()).expect("the document holds it");
    surface.set_volume(0.25);
    surface.set_muted(true);
    #[cfg(feature = "audio")]
    {
        surface.set_audio_bus(acacia_audio::AudioBusId::from_raw(2));
        surface.set_audio_priority(acacia_audio::AudioPriority::new(10));
    }

    let settings = surface.audio();
    assert_eq!(settings.volume(), 0.25);
    assert!(settings.muted());
    #[cfg(feature = "audio")]
    {
        assert_eq!(settings.bus(), acacia_audio::AudioBusId::from_raw(2));
        assert_eq!(settings.priority(), acacia_audio::AudioPriority::new(10));
    }
    assert_eq!(
        surface.get_snapshot().audio,
        settings,
        "the snapshot is where a game reading the rest of the surface takes them from"
    );
}

/// Switching audio off is the one that gives the voice back, so it has to be
/// distinguishable from a mute in what the surface reports.
#[test]
fn disabling_audio_is_not_the_same_reading_as_muting() {
    let (mut state, id) = state_with_surface();
    let mut surface = state.surface(id.token()).expect("the surface is live");

    surface.set_muted(true);
    assert_eq!(surface.audio().mixer_volume(), Some(0.0));

    surface.set_audio_enabled(false);
    assert_eq!(surface.audio().mixer_volume(), None);
    assert!(
        surface.audio().muted(),
        "the mute is remembered for when the audio comes back"
    );
}

#[test]
fn each_surface_asks_for_its_own_sound() {
    let (mut state, id) = state_with_surface();
    let other = VideoSurfaceId::authored(Entity::new(1, 0), "outro");
    state.observe(&other, Entity::new(6, 0));

    state.surface(id.token()).expect("live").set_volume(0.5);

    assert_eq!(state.audio_settings(&id).volume(), 0.5);
    assert_eq!(state.audio_settings(&other).volume(), 1.0);
}
