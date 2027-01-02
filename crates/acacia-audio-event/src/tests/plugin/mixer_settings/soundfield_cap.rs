//! The settings file holding soundfields to an order, through the plugin and the
//! apply path.

use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::output::AmbisonicOrder;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_core::engine::ToScript;
use glam::Vec3;

fn field() -> AmbisonicOrder {
    AmbisonicOrder::new(3).unwrap()
}
const FRAMES: usize = 16 * BLOCK;

fn stereo(order: u8) -> AudioMixerSettings {
    AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::stereo()),
        sample_rate: 48_000,
        buffer_size: BLOCK as u32,
        ambisonic_order: AmbisonicOrder::new(order).unwrap(),
        ..Default::default()
    }
}

fn direction() -> Vec3 {
    Vec3::new(1.0, 1.0, 0.0)
}

/// The left channel's share of a third-order field's energy, as the decoder of
/// `order` would leave it.
fn expected_share(order: AmbisonicOrder) -> f32 {
    let encoded = order.encoding_matrix(direction().to_script()).unwrap();
    let decoder = order.decoding_matrix(&AudioSpeakerLayout::stereo()).unwrap();
    let energy = |output| {
        let gain: f32 = (0..decoder.input_channels())
            .map(|input| decoder.get_gain(output, input).unwrap() * encoded.get_gain(input, 0).unwrap())
            .sum();
        gain * gain
    };
    energy(0) / (energy(0) + energy(1))
}

/// Play a short third-order field through the whole mix and measure the left
/// channel's share while it sounds. It ends by itself, leaving the mix clear.
fn played_share(mix: &mut Mix) -> f32 {
    let encoder = field().encoding_matrix(direction().to_script()).unwrap();
    let channels = usize::from(field().channel_count());
    let mut pcm = Vec::with_capacity(FRAMES * channels);
    for _ in 0..FRAMES {
        pcm.extend((0..channels).map(|channel| 0.25 * encoder.get_gain(channel, 0).unwrap()));
    }
    let clip = AudioClip::buffered(
        pcm.into(),
        48_000,
        field().channel_count(),
        FRAMES as u64,
        FRAMES as f64 / 48_000.0,
    );
    AudioState::of_mut(&mut mix.app.world.resource_mut::<Audio>())
        .play_soundfield(&clip, field(), &AudioPlayOptions::default())
        .unwrap();
    let audio_audio = mix.app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let mut block = Vec::new();
    for _ in 0..8 {
        block = audio.render(BLOCK).unwrap();
    }
    for _ in 0..10 {
        audio.render(BLOCK).unwrap();
    }
    let energy = |channel: usize| -> f32 {
        block
            .iter()
            .skip(channel)
            .step_by(2)
            .map(|sample| sample * sample)
            .sum()
    };
    energy(0) / (energy(0) + energy(1))
}

#[test]
fn a_changed_file_moves_the_next_soundfield_to_the_new_order() {
    let mut mix = Mix::of(stereo(1));
    let first = played_share(&mut mix);
    assert!(
        (first - expected_share(AmbisonicOrder::new(1).unwrap())).abs() < 1e-3,
        "{first}"
    );

    mix.apply(stereo(3));

    let third = played_share(&mut mix);
    assert!((third - expected_share(field())).abs() < 1e-3, "{third}");
    assert!((third - first).abs() > 0.01, "{first} and {third}");
}

#[test]
fn the_file_that_saved_an_order_builds_the_mix_at_it() {
    let mut mix = Mix::of(stereo(3));
    let third = played_share(&mut mix);
    assert!((third - expected_share(field())).abs() < 1e-3, "{third}");
}
