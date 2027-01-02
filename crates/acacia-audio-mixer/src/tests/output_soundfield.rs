use super::*;
use acacia_audio_core::channels::SpeakerInternal;
use acacia_benchmark_support::soundfield_fixture::{HIGHER_ORDERS, ambisonic_direction, loudest};
use acacia_core::engine::ToScript;

fn basis(order: usize, direction: DVec3) -> Vec<f64> {
    let mut output = vec![f64::NAN; (order + 1) * (order + 1)];
    harmonics(order, direction, &mut output);
    output
}

fn unit(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z).normalize()
}

fn speaker_directions(layout: &AudioSpeakerLayout) -> Vec<Option<Vec3>> {
    let rears = (layout)
        .speakers()
        .unwrap()
        .iter()
        .any(|speaker| matches!(speaker, AudioSpeaker::BackLeft | AudioSpeaker::BackRight));
    let speakers = layout.speakers().unwrap();
    speakers
        .iter()
        .map(|speaker| ambisonic_direction((*speaker).position(rears)))
        .collect()
}

fn energy_vector(energy: &[f32], speakers: &[Option<Vec3>]) -> Vec3 {
    energy
        .iter()
        .zip(speakers)
        .filter_map(|(energy, speaker)| speaker.map(|speaker| speaker * *energy))
        .sum()
}

/// Energy each speaker receives from a unit plane wave at `direction`.
fn speaker_energy(order: AmbisonicOrder, layout: &AudioSpeakerLayout, direction: Vec3) -> Vec<f32> {
    let encoded = order.encoding_matrix(direction.to_script()).unwrap();
    let decoder = order.decoding_matrix(layout).unwrap();
    decoded_energy(&encoded, &decoder)
}

fn decoded_energy(encoded: &AudioChannelMixMatrix, decoder: &AudioChannelMixMatrix) -> Vec<f32> {
    (0..decoder.output_channels())
        .map(|row| {
            let gain: f32 = (0..decoder.input_channels())
                .map(|column| decoder.get_gain(row, column).unwrap() * encoded.get_gain(column, 0).unwrap())
                .sum();
            gain * gain
        })
        .collect()
}

#[test]
fn harmonics_match_the_published_ambix_polynomials_through_third_order() {
    for direction in [
        unit(1.0, 0.0, 0.0),
        unit(0.0, 0.0, 1.0),
        unit(0.0, 0.0, -1.0),
        unit(0.3, -0.7, 0.2),
        unit(-0.8, 0.1, -0.5),
    ] {
        let DVec3 { x, y, z } = direction;
        let (r3, r15) = (3.0_f64.sqrt(), 15.0_f64.sqrt());
        let expected = [
            1.0,
            y,
            z,
            x,
            r3 * x * y,
            r3 * y * z,
            0.5 * (3.0 * z * z - 1.0),
            r3 * x * z,
            0.5 * r3 * (x * x - y * y),
            (5.0_f64 / 8.0).sqrt() * y * (3.0 * x * x - y * y),
            r15 * x * y * z,
            (3.0_f64 / 8.0).sqrt() * y * (5.0 * z * z - 1.0),
            0.5 * z * (5.0 * z * z - 3.0),
            (3.0_f64 / 8.0).sqrt() * x * (5.0 * z * z - 1.0),
            0.5 * r15 * z * (x * x - y * y),
            (5.0_f64 / 8.0).sqrt() * x * (x * x - 3.0 * y * y),
        ];
        for (channel, (actual, expected)) in basis(3, direction).iter().zip(expected).enumerate() {
            assert!(
                (actual - expected).abs() < 1e-12,
                "{direction} channel {channel}: {actual} != {expected}"
            );
        }
    }
}

/// In SN3D, the harmonics of a band sum to the Legendre polynomial of the angle
/// between two directions. At fifth order this reaches every coefficient.
#[test]
fn harmonics_obey_the_addition_theorem_through_fifth_order() {
    let directions = [
        unit(1.0, 0.0, 0.0),
        unit(0.0, 0.0, 1.0),
        unit(0.3, -0.7, 0.2),
        unit(-0.8, 0.1, -0.5),
        unit(0.05, 0.02, -0.99),
    ];
    for a in directions {
        for b in directions {
            let (left, right) = (basis(5, a), basis(5, b));
            let x = a.dot(b);
            let mut legendre = [1.0, x, 0.0, 0.0, 0.0, 0.0];
            for l in 1..5 {
                legendre[l + 1] = ((2 * l + 1) as f64 * x * legendre[l] - l as f64 * legendre[l - 1]) / (l + 1) as f64;
            }
            for (l, expected) in legendre.into_iter().enumerate() {
                let sum: f64 = (l * l..(l + 1) * (l + 1))
                    .map(|channel| left[channel] * right[channel])
                    .sum();
                assert!((sum - expected).abs() < 1e-12, "band {l}: {sum} != {expected}");
            }
        }
    }
}

#[test]
fn no_value_or_file_holds_an_order_that_does_not_exist() {
    for bad in [0, 6, 9] {
        assert!(AmbisonicOrder::new(bad).is_err());
        assert!(acacia_binary::from_value::<AmbisonicOrder>(acacia_binary::to_value(bad).unwrap()).is_err());
    }
    let fifth = acacia_binary::from_value::<AmbisonicOrder>(acacia_binary::to_value(5u8).unwrap());
    assert_eq!(fifth.unwrap(), AmbisonicOrder::new(5).unwrap());
}

#[test]
fn encoding_refuses_a_bad_direction() {
    for direction in [Vec3::ZERO, Vec3::NAN, Vec3::INFINITY] {
        assert!(
            AmbisonicOrder::new(3)
                .unwrap()
                .encoding_matrix(direction.to_script())
                .is_err()
        );
    }
    assert_eq!(
        AmbisonicOrder::new(5)
            .unwrap()
            .encoding_matrix(Vector3::UNIT_X)
            .unwrap()
            .output_channels(),
        36
    );
}

/// The known direction is each speaker of each layout: the energy vector must
/// point at it, its share must rise with the order, and LFE must stay silent.
/// From third order on it is also the loudest. At second order the max-rE lobe
/// reaches 39 degrees to each side, past the 30 degrees from the center of 5.1
/// to its neighbors, so those three share it and only the vector holds it there.
#[test]
fn energy_gathers_at_the_speaker_of_a_known_direction_as_the_order_rises() {
    const LEAST_SHARE: [f32; 4] = [0.3, 0.45, 0.6, 0.7];
    for layout in [
        AudioSpeakerLayout::quad(),
        AudioSpeakerLayout::surround_5_1(),
        AudioSpeakerLayout::surround_7_1(),
        AudioSpeakerLayout::surround_7_1_4(),
    ] {
        let rears = (layout)
            .speakers()
            .unwrap()
            .iter()
            .any(|speaker| matches!(speaker, AudioSpeaker::BackLeft | AudioSpeaker::BackRight));
        let positions = speaker_directions(&layout);
        for (index, speaker) in layout.speakers().unwrap().iter().enumerate() {
            let Some(direction) = ambisonic_direction((*speaker).position(rears)) else {
                for value in HIGHER_ORDERS {
                    let energy = speaker_energy(AmbisonicOrder::new(value).unwrap(), &layout, Vec3::X);
                    assert_eq!(energy[index], 0.0, "LFE must stay silent");
                }
                continue;
            };
            let mut previous = 0.0;
            for (value, least) in HIGHER_ORDERS.into_iter().zip(LEAST_SHARE) {
                let energy = speaker_energy(AmbisonicOrder::new(value).unwrap(), &layout, direction);
                if value > 2 {
                    assert_eq!(loudest(&energy), index, "{layout:?} {speaker:?} {value}");
                }
                let share = energy[index] / energy.iter().sum::<f32>();
                assert!(
                    share > previous - 0.01,
                    "{layout:?} {speaker:?} order {value}: {share} after {previous}"
                );
                assert!(share > least, "{layout:?} {speaker:?} {value}: {share}");
                let error = energy_vector(&energy, &positions).angle_between(direction).to_degrees();
                assert!(error < 10.0, "{layout:?} {speaker:?} {value}: {error} degrees");
                previous = share;
            }
        }
    }
}

/// The energy vector points at where the field says the sound is, also between
/// speakers. This needs a layout with height, and fails for a decoder that
/// reverses an axis or confuses the channel order.
#[test]
fn the_energy_vector_follows_directions_between_speakers() {
    let layout = AudioSpeakerLayout::surround_7_1_4();
    let speakers = speaker_directions(&layout);
    for direction in [
        Vec3::new(1.0, 0.2, 0.3),
        Vec3::new(0.4, 1.0, 0.2),
        Vec3::new(-0.7, -0.6, 0.4),
        Vec3::new(0.2, -1.0, 0.6),
    ] {
        let direction = direction.normalize();
        for value in HIGHER_ORDERS {
            let energy = speaker_energy(AmbisonicOrder::new(value).unwrap(), &layout, direction);
            let error = energy_vector(&energy, &speakers).angle_between(direction).to_degrees();
            assert!(error < 20.0, "{direction} order {value}: {error} degrees");
        }
    }
}

/// Raising the order must not change the level: averaged over the whole sphere
/// each decoder holds the energy of first order on that layout, and the average
/// here comes from directions, not from the formula the decoder scales by.
#[test]
fn mean_energy_matches_first_order_at_every_order() {
    let directions: Vec<Vec3> = (0..VIRTUAL_SPEAKERS)
        .step_by(3)
        .map(|index| virtual_speaker(index).as_vec3())
        .collect();
    let mean = |value: u8, layout: &AudioSpeakerLayout| {
        let decoder = AmbisonicOrder::new(value).unwrap().decoding_matrix(layout).unwrap();
        directions
            .iter()
            .map(|direction| {
                let encoded = AmbisonicOrder::new(value)
                    .unwrap()
                    .encoding_matrix(direction.to_script())
                    .unwrap();
                decoded_energy(&encoded, &decoder).iter().sum::<f32>()
            })
            .sum::<f32>()
            / directions.len() as f32
    };
    for layout in [
        AudioSpeakerLayout::stereo(),
        AudioSpeakerLayout::quad(),
        AudioSpeakerLayout::surround_5_1(),
        AudioSpeakerLayout::surround_7_1_4(),
    ] {
        let first = mean(1, &layout);
        for value in HIGHER_ORDERS {
            let higher = mean(value, &layout);
            assert!(
                (higher / first - 1.0).abs() < 0.03,
                "{layout:?} order {value}: {higher} against {first}"
            );
        }
    }
}

#[test]
fn stereo_keeps_left_and_right_and_mono_keeps_only_the_omni_channel() {
    let stereo = AudioSpeakerLayout::stereo();
    for value in HIGHER_ORDERS {
        let left = speaker_energy(AmbisonicOrder::new(value).unwrap(), &stereo, Vec3::Y);
        let right = speaker_energy(AmbisonicOrder::new(value).unwrap(), &stereo, -Vec3::Y);
        assert!(left[0] > left[1] * 20.0, "{left:?}");
        assert!(right[1] > right[0] * 20.0, "{right:?}");
        let front = speaker_energy(AmbisonicOrder::new(value).unwrap(), &stereo, Vec3::X);
        assert!((front[0] - front[1]).abs() < 1e-3, "{front:?}");

        let mono = AmbisonicOrder::new(value)
            .unwrap()
            .decoding_matrix(&AudioSpeakerLayout::mono())
            .unwrap();
        assert_eq!(mono.get_gain(0, 0).unwrap(), 1.0);
        assert!(mono.gains()[1..].iter().all(|gain| *gain == 0.0));
    }
}

#[test]
fn decoding_refuses_a_layout_without_named_speakers() {
    let discrete = AudioSpeakerLayout::for_channels(12).unwrap();
    for value in [1, 3] {
        assert!(AmbisonicOrder::new(value).unwrap().decoding_matrix(&discrete).is_err());
    }
}

#[test]
fn rotating_the_field_moves_its_energy_with_it() {
    let layout = AudioSpeakerLayout::surround_7_1();
    let left = layout
        .speakers()
        .unwrap()
        .iter()
        .position(|speaker| *speaker == AudioSpeaker::SideLeft)
        .unwrap();
    // A quarter turn about up carries forward to left.
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    for value in [1, 2, 3, 4, 5] {
        let encoded = AmbisonicOrder::new(value)
            .unwrap()
            .encoding_matrix(Vector3::UNIT_X)
            .unwrap();
        let decoder = AmbisonicOrder::new(value)
            .unwrap()
            .rotated_decoding_matrix(&layout, turn.to_script())
            .unwrap();
        let energy = decoded_energy(&encoded, &decoder);
        assert_eq!(loudest(&energy), left, "order {value}: {energy:?}");
    }
    for bad in [Quat::from_array([0.0; 4]), Quat::from_array([f32::NAN; 4])] {
        assert!(
            AmbisonicOrder::new(3)
                .unwrap()
                .rotated_decoding_matrix(&layout, bad.to_script())
                .is_err()
        );
    }
}

/// First order is exactly what `AudioAmbisonicFormat` builds today, at every layout.
#[test]
fn first_order_matrices_are_the_existing_ones() {
    for direction in [Vec3::X, Vec3::new(0.3, -0.7, 0.2)] {
        assert_eq!(
            AmbisonicOrder::new(1)
                .unwrap()
                .encoding_matrix(direction.to_script())
                .unwrap()
                .gains(),
            AudioAmbisonicFormat::Ambix
                .encoding_matrix(direction.to_script())
                .unwrap()
                .gains()
        );
    }
    for layout in [
        AudioSpeakerLayout::mono(),
        AudioSpeakerLayout::stereo(),
        AudioSpeakerLayout::quad(),
        AudioSpeakerLayout::surround_5_1(),
        AudioSpeakerLayout::surround_7_1(),
        AudioSpeakerLayout::surround_7_1_4(),
    ] {
        assert_eq!(
            AmbisonicOrder::new(1)
                .unwrap()
                .decoding_matrix(&layout)
                .unwrap()
                .gains(),
            AudioAmbisonicFormat::Ambix.decoding_matrix(&layout).unwrap().gains()
        );
    }
}
