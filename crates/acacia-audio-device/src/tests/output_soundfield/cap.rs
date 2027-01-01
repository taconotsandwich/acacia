//! The mix-wide decode cap: `AudioMixerSettings::ambisonic_order` holds a soundfield of
//! a higher order to the decoder of that order.

use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_core::engine::ToScript;

use super::*;
use acacia_audio_core::{channels::AudioSpeaker, channels::AudioSpeakerLayout};
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::schema::output::AmbisonicOrder;

const FIELD: AmbisonicOrder = AmbisonicOrder(3);

fn front_left() -> (AudioSpeakerLayout, usize, Vec3) {
    let layout = AudioSpeakerLayout::surround_5_1();
    let speakers = layout.speakers().unwrap();
    let left = speakers
        .iter()
        .position(|speaker| *speaker == AudioSpeaker::FrontLeft)
        .unwrap();
    let direction = ambisonic_direction(
        (AudioSpeaker::FrontLeft).position(
            (layout)
                .speakers()
                .unwrap()
                .iter()
                .any(|speaker| matches!(speaker, AudioSpeaker::BackLeft | AudioSpeaker::BackRight)),
        ),
    )
    .unwrap();
    (layout, left, direction)
}

/// The energy of a field of `FIELD` order under `cap`, speaker by speaker, over
/// whole blocks of the real render.
fn rendered_energy(cap: AmbisonicOrder, layout: &AudioSpeakerLayout, direction: Vec3) -> Vec<f32> {
    let mut harness = Harness::new(layout.clone());
    harness.audio.set_soundfield_order_cap(cap);
    let (clip, _) = encoded_clip(FIELD, direction);
    harness.audio.play_soundfield(&clip, FIELD, &looping()).unwrap();
    let output = harness.render(4_800, 128);
    let mut energy = vec![0.0; harness.channels];
    for frame in output.chunks_exact(harness.channels) {
        for (speaker, sample) in energy.iter_mut().zip(frame) {
            *speaker += sample * sample;
        }
    }
    energy
}

fn assert_gains(output: &[f32], tone: &[f32], gains: &[f32], channels: usize) {
    for (frame, sample) in output.chunks_exact(channels).zip(tone) {
        for (actual, gain) in frame.iter().zip(gains) {
            let expected = sample * gain;
            assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
        }
    }
}

/// The field keeps its 16 channels, and only the first four reach the mix, as if
/// the file held a first-order field at that direction.
#[test]
fn a_cap_decodes_a_higher_order_field_as_the_lower_order_of_its_direction() {
    let (layout, _, direction) = front_left();
    let mut harness = Harness::new(layout.clone());
    harness.audio.set_soundfield_order_cap(AmbisonicOrder(1));
    let (clip, tone) = encoded_clip(FIELD, direction);
    harness.audio.play_soundfield(&clip, FIELD, &looping()).unwrap();
    let output = harness.render(2_048, 128);
    let gains = decoded_gains(AmbisonicOrder(1), &layout, direction);
    assert_gains(&output, &tone, &gains, harness.channels);
}

/// The proof the row means something: the same file, the same direction, and the
/// speaker it names holds less of the energy under the lower cap.
#[test]
fn raising_the_cap_gathers_a_known_direction_on_its_speaker() {
    let (layout, left, direction) = front_left();
    let share = |cap| {
        let energy = rendered_energy(cap, &layout, direction);
        assert_eq!(loudest(&energy), left, "{energy:?}");
        energy[left] / energy.iter().sum::<f32>()
    };
    let (first, third) = (share(AmbisonicOrder(1)), share(AmbisonicOrder(3)));
    assert!(
        third > first + 0.05,
        "third order holds {third} of the energy, first order {first}"
    );
}

#[test]
fn a_field_below_the_cap_keeps_its_own_order() {
    let (layout, _, direction) = front_left();
    let mut harness = Harness::new(layout.clone());
    harness.audio.set_soundfield_order_cap(AmbisonicOrder(5));
    let (clip, tone) = encoded_clip(AmbisonicOrder(2), direction);
    harness
        .audio
        .play_soundfield(&clip, AmbisonicOrder(2), &looping())
        .unwrap();
    let output = harness.render(2_048, 128);
    let gains = decoded_gains(AmbisonicOrder(2), &layout, direction);
    assert_gains(&output, &tone, &gains, harness.channels);
}

/// A rotation builds a new decoder, which the cap holds too. Turning the field
/// from the left speaker's direction by a quarter turn matches a first-order
/// field turned the same way.
#[test]
fn rotating_a_field_keeps_it_under_the_cap() {
    let (layout, _, direction) = front_left();
    let rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let mut harness = Harness::new(layout.clone());
    harness.audio.set_soundfield_order_cap(AmbisonicOrder(1));
    let (clip, tone) = encoded_clip(FIELD, direction);
    let voice = harness.audio.play_soundfield(&clip, FIELD, &looping()).unwrap();
    harness.render(128, 128);
    harness.audio.rotate_soundfield(voice, FIELD, rotation).unwrap();
    let output = harness.render(1_024, 128);

    let encoded = AmbisonicOrder(1).encoding_matrix(direction.to_script()).unwrap();
    let decoder = AmbisonicOrder(1)
        .rotated_decoding_matrix(&layout, rotation.to_script())
        .unwrap();
    let gains: Vec<f32> = (0..decoder.output_channels())
        .map(|row| {
            (0..decoder.input_channels())
                .map(|column| decoder.get_gain(row, column).unwrap() * encoded.get_gain(column, 0).unwrap())
                .sum()
        })
        .collect();
    assert_gains(&output, &tone[128..], &gains, harness.channels);
}

#[test]
fn a_file_cannot_ask_for_an_order_that_does_not_exist() {
    for bad in [0, 6, 9] {
        let config = AudioMixerSettings {
            ambisonic_order: AmbisonicOrder(bad),
            ..Default::default()
        };
        let error = config.validate().unwrap_err();
        assert!(
            matches!(
                error,
                acacia_app::SettingsError::InvalidValue { ref field, .. } if field == "ambisonic_order"
            ),
            "{error:?}"
        );
    }
}
