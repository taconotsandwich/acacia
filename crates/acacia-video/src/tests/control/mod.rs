use super::*;
use acacia_audio::engine::RawId as _;
use acacia_core::engine::EntityBits;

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
fn a_command_for_no_live_surface_is_refused() {
    let (mut state, id) = state_with_surface();

    assert_eq!(state.play(id.surface()), Ok(()));
    let gone = VideoSurfaceId::authored(Entity::new(1, 0), "outro").surface();
    for unknown in [gone, VideoSurface::NONE] {
        assert_eq!(state.play(unknown), Err(VideoSurfaceError::UnknownSurface));
        assert_eq!(state.set_volume(unknown, 0.5), Err(VideoSurfaceError::UnknownSurface));
        assert_eq!(state.clear_source(unknown), Err(VideoSurfaceError::UnknownSurface));
        assert_eq!(state.snapshot(unknown), None);
    }
}

#[test]
fn a_value_no_surface_can_take_is_refused_and_changes_nothing() {
    let (mut state, id) = state_with_surface();
    let surface = id.surface();
    state.set_speed(surface, 0.5).expect("the speed is valid");
    state.set_volume(surface, 0.25).expect("the volume is valid");

    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(state.set_speed(surface, bad), Err(VideoSurfaceError::InvalidSpeed));
        assert_eq!(state.set_volume(surface, bad), Err(VideoSurfaceError::InvalidVolume));
    }
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(state.seek(surface, bad), Err(VideoSurfaceError::InvalidPosition));
    }

    let snapshot = state.snapshot(surface).expect("the surface is live");
    assert_eq!((snapshot.speed, snapshot.volume), (0.5, 0.25));
    assert_eq!(state.sessions[&id].pending_seek(), None);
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
        Some(id.surface())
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
        Some(id.surface())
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
        Some(other.surface())
    );
}

#[test]
fn the_transport_commands_reach_the_session() {
    let (mut state, id) = state_with_surface();
    let surface = id.surface();

    state.play(surface).expect("the surface is live");
    assert_eq!(
        state.snapshot(surface).expect("the surface is live").state,
        VideoPlaybackState::Playing
    );

    state.pause(surface).expect("the surface is live");
    assert_eq!(
        state.snapshot(surface).expect("the surface is live").state,
        VideoPlaybackState::Paused
    );

    state.play(surface).expect("the surface is live");
    state.stop(surface).expect("the surface is live");
    assert_eq!(
        state.snapshot(surface).expect("the surface is live").state,
        VideoPlaybackState::Stopped
    );

    state.set_looping(surface, true).expect("the surface is live");
    state.set_speed(surface, 0.5).expect("the surface is live");
    let snapshot = state.snapshot(surface).expect("the surface is live");
    assert!(snapshot.is_looping);
    assert_eq!(snapshot.speed, 0.5);
}

#[test]
fn a_seek_is_held_for_the_next_tick_and_the_last_one_wins() {
    let (mut state, id) = state_with_surface();
    let surface = id.surface();

    state.seek(surface, 0.2).expect("the surface is live");
    state.seek(surface, 0.5).expect("the surface is live");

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

    let surface = id.surface();
    state.play(surface).expect("the surface is live");
    state.seek(surface, 1.0).expect("the surface is live");
    state.set_speed(surface, 2.0).expect("the surface is live");

    let snapshot = state.snapshot(surface).expect("the surface is live");
    assert_eq!(snapshot.state, VideoPlaybackState::Stopped);
    assert_eq!(snapshot.error, Some(VideoPlaybackError::source("no such file")));
}

/// The element existing is what makes the surface exist. A `<video>` with no
/// source yet is the case a game most wants to address, since handing it one is
/// the whole point.
#[test]
fn a_surface_with_no_source_yet_is_still_addressable() {
    let mut state = VideoState::new();
    let id = VideoSurfaceId::authored(Entity::new(1, 0), "intro");

    assert!(state.snapshot(id.surface()).is_none());

    state.observe(&id, Entity::new(5, 0));
    let bound = id.surface();
    let readiness = |state: &VideoState| state.snapshot(bound).map(|snapshot| snapshot.readiness);
    assert_eq!(readiness(&state), Some(VideoReadiness::NoSource));
    let clip = acacia_core::AssetRef::new(acacia_core::AssetId::new());
    state.set_source(bound, clip).expect("the surface is live");

    let snapshot = state.snapshot(bound).expect("the surface is live");
    assert_eq!(snapshot.generation, 0);
    assert_eq!(snapshot.readiness, VideoReadiness::Loading);
    assert!(snapshot.error.is_none());
    assert_eq!(state.source_request(&id), Some(&SourceRequest::Set(clip)));

    state.clear_source(bound).expect("the surface is live");
    assert_eq!(readiness(&state), Some(VideoReadiness::NoSource));
}

#[test]
fn a_reference_to_no_clip_is_refused() {
    let (mut state, id) = state_with_surface();

    let nothing = acacia_core::AssetRef::new(acacia_core::AssetId::NIL);
    assert_eq!(
        state.set_source(id.surface(), nothing),
        Err(VideoSurfaceError::EmptyClip)
    );
    assert_eq!(state.source_request(&id), None);
}

#[test]
fn a_cleared_source_is_recorded_rather_than_forgotten() {
    let (mut state, id) = state_with_surface();

    state.clear_source(id.surface()).expect("the surface is live");

    assert_eq!(state.source_request(&id), Some(&SourceRequest::Clear));
    assert!(
        state.snapshot(id.surface()).is_some(),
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

    let surface = id.surface();
    state.set_volume(surface, 0.25).expect("the surface is live");
    state.set_muted(surface, true).expect("the surface is live");
    #[cfg(feature = "audio")]
    {
        state
            .set_audio_bus(surface, acacia_audio::AudioBusId::from_raw(2))
            .expect("the surface is live");
        state
            .set_audio_priority(surface, acacia_audio::AudioPriority::new(10))
            .expect("the surface is live");
    }

    let settings = state.audio_settings(&id);
    assert_eq!(settings.volume(), 0.25);
    assert!(settings.muted());
    #[cfg(feature = "audio")]
    {
        assert_eq!(settings.bus(), acacia_audio::AudioBusId::from_raw(2));
        assert_eq!(settings.priority(), acacia_audio::AudioPriority::new(10));
    }
    let snapshot = state.snapshot(surface).expect("the surface is live");
    assert_eq!(snapshot.volume, 0.25);
    assert!(snapshot.is_muted);
    assert!(snapshot.audio_enabled);
    #[cfg(feature = "audio")]
    {
        assert_eq!(snapshot.audio_bus, acacia_audio::AudioBusId::from_raw(2));
        assert_eq!(snapshot.audio_priority, acacia_audio::AudioPriority::new(10));
    }
}

/// Switching audio off is the one that gives the voice back, so it has to be
/// distinguishable from a mute in what the surface reports.
#[test]
fn disabling_audio_is_not_the_same_reading_as_muting() {
    let (mut state, id) = state_with_surface();
    let surface = id.surface();

    state.set_muted(surface, true).expect("the surface is live");
    assert_eq!(state.audio_settings(&id).mixer_volume(), Some(0.0));

    state.set_audio_enabled(surface, false).expect("the surface is live");
    assert_eq!(state.audio_settings(&id).mixer_volume(), None);
    assert!(
        state.audio_settings(&id).muted(),
        "the mute is remembered for when the audio comes back"
    );
}

#[test]
fn each_surface_asks_for_its_own_sound() {
    let (mut state, id) = state_with_surface();
    let other = VideoSurfaceId::authored(Entity::new(1, 0), "outro");
    state.observe(&other, Entity::new(6, 0));

    state.set_volume(id.surface(), 0.5).expect("the surface is live");

    assert_eq!(state.audio_settings(&id).volume(), 0.5);
    assert_eq!(state.audio_settings(&other).volume(), 1.0);
}
