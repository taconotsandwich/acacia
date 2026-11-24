use super::*;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_spatial::spatial::ListenerState;

#[test]
fn stop_voice_applies_fade() {
    let sample_rate = 48000u32;
    let fade_ms = 200u32;
    let duration_samples = (sample_rate as u64 * fade_ms as u64 / 1000) as u32;

    let mut fade = FadeState::new_fade_out(
        duration_samples,
        acacia_audio_mixer::voice::fade::FadeShape::Linear,
    );

    assert!(fade.active, "fade should be active after creation");
    assert!(
        (fade.current - 1.0).abs() < f32::EPSILON,
        "fade should start at 1.0"
    );
    assert!(
        (fade.target - 0.0).abs() < f32::EPSILON,
        "fade target should be 0.0"
    );

    for _ in 0..(duration_samples / 2) {
        fade.advance();
    }

    assert!(fade.active, "fade should still be active at halfway point");
    assert!(
        fade.current > 0.0,
        "current gain should still be above 0 at halfway"
    );
    assert!(
        fade.current < 1.0,
        "current gain should have decreased from 1.0"
    );

    for _ in 0..=(duration_samples / 2) {
        fade.advance();
    }

    assert!(
        fade.is_complete(),
        "fade should be complete after full duration"
    );
    assert!(
        (fade.current - 0.0).abs() < f32::EPSILON,
        "final gain should be 0.0"
    );
}

// Test 17: corrupt_ogg_decode_error
// Pass garbage bytes, assert Err(AudioError::Decode) or similar.
// Gated with the decoder it drives: `wav` and `vorbis` are opt-in features
// of acacia-audio, so a build without one has no module for this to call.
#[cfg(feature = "vorbis")]
#[test]
fn corrupt_ogg_decode_error() {
    use acacia_audio_codec::stream::vorbis::VorbisDecoder;

    let garbage = b"this is definitely not a valid ogg vorbis file \x00\xff\xfe";
    let result = VorbisDecoder::new(garbage);

    assert!(result.is_err(), "corrupt OGG bytes should return an error");

    if let Err(err) = result {
        let err_str = err.to_string();
        assert!(!err_str.is_empty(), "error should have a description");
    }
}

// Test 18: unsupported_format_rejection
// Attempt to load wrong format bytes into WAV decoder, assert error.
// Gated with the decoder it drives: `wav` and `vorbis` are opt-in features
// of acacia-audio, so a build without one has no module for this to call.
#[cfg(feature = "wav")]
#[test]
fn unsupported_format_rejection() {
    use acacia_audio_codec::stream::wav::WavDecoder;

    let fake_ogg = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    let result = WavDecoder::new(fake_ogg);

    assert!(result.is_err(), "WAV decoder should reject non-WAV bytes");

    if let Err(err) = result {
        let err_str = err.to_string();
        assert!(!err_str.is_empty(), "error should have a description");
    }
}

// Test 19: bus_id_out_of_range_no_panic
// SetBusMute with invalid BusId should not panic; also test ListenerState::default() is at origin.
#[test]
fn bus_id_out_of_range_no_panic() {
    let config = default_config();
    let mut mixer = MixerEngine::new_from_config(&config);

    mixer
        .apply_command(AudioCommand::SetBusMute {
            bus_id: BusId(999),
            muted: true,
        })
        .unwrap();

    for bus in &mixer.graph.buses {
        assert!(
            !bus.muted,
            "bus {} should not be muted after invalid command",
            bus.id
        );
    }

    let listener = ListenerState::default();
    assert_eq!(
        listener.position,
        Vec3::ZERO,
        "default listener position must be at origin"
    );
    assert_eq!(
        listener.velocity,
        Vec3::ZERO,
        "default listener velocity must be zero"
    );
    assert_eq!(
        listener.forward,
        Vec3::Z,
        "default listener forward must be +Z"
    );
    assert_eq!(listener.up, Vec3::Y, "default listener up must be +Y");
}
