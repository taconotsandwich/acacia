use acacia_audio::{Audio, AudioInputSession, engine::AudioState};

pub(super) fn assert_duplex(app: &acacia_app::App, capture: &AudioInputSession) {
    let output = AudioState::of(&app.world.resource::<Audio>())
        .output_format()
        .unwrap()
        .buffering;
    let input = capture.format().unwrap();
    // cpal 0.18.2 keeps PulseAudio's negotiated buffer attributes private, so
    // each direction reports the frames asked for and the frames per callback.
    for (value, playback) in [(output, true), (input.buffering, false)] {
        eprintln!("Acacia playback {playback}: {value:?}");
        assert_eq!(value.requested_frames, Some(256));
        assert!(value.callback_frames.unwrap() > 0);
    }
}
