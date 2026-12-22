use super::*;

use acacia_core::AssetId;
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

    assert!(state.surface_by_element(Entity::new(2, 0), "intro").is_none());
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

    state.observe(&id);
    let mut bound = state.surface(id.token()).expect("the document holds it");
    bound.set_source("clip.webm");

    let snapshot = bound.get_snapshot();
    assert_eq!(snapshot.generation, 0);
    assert_eq!(snapshot.readiness, VideoReadiness::Loading);
    assert!(snapshot.last_error.is_none());
    assert_eq!(state.source_request(&id), Some(&SourceRequest::Set("clip.webm".into())));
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
    state.observe(&id);

    let mut surface = state.surface(id.token()).expect("the document holds it");
    surface.set_volume(0.25);
    surface.set_muted(true);
    #[cfg(feature = "audio")]
    {
        surface.set_audio_bus(acacia_audio::AudioBusId(2));
        surface.set_audio_priority(acacia_audio::AudioPriority(10));
    }

    let settings = surface.audio();
    assert_eq!(settings.volume(), 0.25);
    assert!(settings.muted());
    #[cfg(feature = "audio")]
    {
        assert_eq!(settings.bus(), acacia_audio::AudioBusId(2));
        assert_eq!(settings.priority(), acacia_audio::AudioPriority(10));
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
    state.observe(&other);

    state.surface(id.token()).expect("live").set_volume(0.5);

    assert_eq!(state.audio_settings(&id).volume(), 0.5);
    assert_eq!(state.audio_settings(&other).volume(), 1.0);
}

/// Presentation is a property of the box, which a surface has before it has a
/// clip and keeps after one fails -- so, like the audio settings, it answers on
/// a surface with no session.
#[test]
fn the_presentation_applies_to_a_surface_with_no_session() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");
    state.observe(&id);

    let mut surface = state.surface(id.token()).expect("the document holds it");
    assert_eq!(
        surface.presentation(),
        VideoPresentation::default(),
        "contain and centred until something says otherwise"
    );

    surface.set_fit(VideoFit::Cover);
    surface.set_alignment(0.0, 1.0);

    assert_eq!(surface.presentation().fit(), VideoFit::Cover);
    assert_eq!(surface.presentation().alignment(), [0.0, 1.0]);
    assert_eq!(
        surface.get_snapshot().presentation,
        surface.presentation(),
        "the snapshot is where a game reading the rest of the surface takes it from"
    );
}

/// A source change replaces the session, so anything kept there would come back
/// at its default on the next clip. This is the same reason the audio settings
/// live on the surface, checked for the setting that has no session to lose.
#[test]
fn the_presentation_outlives_the_clip_it_was_set_on() {
    let (mut state, id) = state_with_surface();
    state.surface(id.token()).expect("live").set_fit(VideoFit::Native);

    state.open(
        id.clone(),
        PlaybackSession::new(Handle::new(AssetId::new()), "other.webm".into(), state.budget()),
    );

    assert_eq!(state.presentation(&id).fit(), VideoFit::Native);
}
