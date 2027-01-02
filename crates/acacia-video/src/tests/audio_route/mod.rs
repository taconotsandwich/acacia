use acacia_audio::engine::AudioClockInternal as _;
use std::sync::Arc;

use acacia_audio::{AudioClock, AudioMixerSettings, engine::AudioState};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_core::AssetId;
use acacia_loader::Handle;

use super::{effective_audio_speed, route_audio_and_master};
use crate::audio_settings::VideoAudioSettings;
use crate::clip::VideoClip;
use crate::decode::budget::DecodeBudget;
use crate::session::PlaybackSession;

#[test]
fn mixer_speed_floor_matches_the_audio_timeline() {
    assert_eq!(effective_audio_speed(0.0), 0.0);
    assert_eq!(effective_audio_speed(0.005), 0.01);
    assert_eq!(effective_audio_speed(0.5), 0.5);
}

#[test]
fn playing_at_zero_speed_does_not_open_an_audio_stream() {
    const WEBM: &[u8] = include_bytes!("../../decode/fixtures/contracts/tiny_av1_opus.webm");

    let clip = Arc::new(VideoClip::from_bytes_internal(WEBM).expect("fixture loads"));
    let mut session = PlaybackSession::new(
        Handle::new(AssetId::new()),
        "clip.webm".into(),
        Arc::new(DecodeBudget::for_host()),
    );
    session.set_speed(0.0);
    session.play();

    let config = AudioMixerSettings::default();
    let mixer = MixerEngine::new_from_config(&config);
    let clock = AudioClock::from_dsp(mixer.clock_handle());
    let (command_tx, _command_rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    let audio_state = AudioState::new(command_tx, &config);

    let master = route_audio_and_master(
        &mut session,
        &clip,
        1,
        VideoAudioSettings::default(),
        Some(&audio_state),
        Some(&clock),
    )
    .expect("routing at zero speed succeeds");

    assert_eq!(master, None);
    assert!(session.audio.stream.is_none());
    assert!(session.audio.voice.is_none());
}
