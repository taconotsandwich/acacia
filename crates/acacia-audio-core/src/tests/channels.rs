use crate::channels::matrix::ChannelMixMatrixInternal;
use crate::{AudioChannelMixMatrix, AudioSpeaker, AudioSpeakerLayout};

#[test]
fn wave_masks_preserve_speaker_order_and_reject_ambiguous_counts() {
    let side = AudioSpeakerLayout::from_wave_mask(0x60f, 6).unwrap();
    let rear = AudioSpeakerLayout::from_wave_mask(0x3f, 6).unwrap();
    assert_eq!(side, AudioSpeakerLayout::surround_5_1());
    assert_eq!(rear.speakers().unwrap()[4], AudioSpeaker::BackLeft);
    assert_eq!(side.wave_mask(), Some(0x60f));
    assert_eq!(rear.wave_mask(), Some(0x3f));
    assert!(AudioSpeakerLayout::from_wave_mask(0x60f, 8).is_err());
    assert!(AudioSpeakerLayout::from_wave_mask(1 << 31, 1).is_err());
    assert!(AudioSpeakerLayout::from_wave_mask(0, 0).is_err());
    let discrete = AudioSpeakerLayout::from_wave_mask(0, 6).unwrap();
    assert!(discrete.speakers().is_none());
    assert!(discrete.is_discrete());
    assert!(!side.is_discrete());
    let most = AudioSpeakerLayout::MAX_CHANNELS as u16;
    assert!(AudioSpeakerLayout::from_wave_mask(0, most).is_ok());
    assert!(AudioSpeakerLayout::from_wave_mask(0, most + 1).is_err());
    let swapped = AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap();
    assert_eq!(swapped.wave_mask(), None);
    assert!(AudioSpeakerLayout::new(vec![AudioSpeaker::FrontLeft; 2]).is_err());
}

#[test]
fn named_channels_are_reordered_and_lfe_is_not_folded_into_stereo() {
    let input = AudioSpeakerLayout::new(vec![
        AudioSpeaker::LowFrequency,
        AudioSpeaker::FrontRight,
        AudioSpeaker::FrontCenter,
        AudioSpeaker::SideLeft,
        AudioSpeaker::FrontLeft,
        AudioSpeaker::SideRight,
    ])
    .unwrap();
    let matrix = AudioChannelMixMatrix::for_layouts(&input, &AudioSpeakerLayout::stereo());
    let mut output = [0.0; 2];
    matrix
        .process(&[1000.0, 2.0, 4.0, 8.0, 1.0, 16.0], &mut output)
        .unwrap();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert!((output[0] - (1.0 + 12.0 * half)).abs() < 1e-5);
    assert!((output[1] - (2.0 + 20.0 * half)).abs() < 1e-5);
    let output_layout = AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap();
    let mut swapped = [0.0; 2];
    AudioChannelMixMatrix::for_layouts(&input, &output_layout)
        .process(&[1000.0, 2.0, 4.0, 8.0, 1.0, 16.0], &mut swapped)
        .unwrap();
    assert_eq!(swapped, [output[1], output[0]]);
}

#[test]
fn upmix_keeps_matching_speakers_and_does_not_create_surround_or_lfe_content() {
    let matrix =
        AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::stereo(), &AudioSpeakerLayout::surround_7_1_4());
    let mut output = [99.0; 12];
    matrix.process(&[0.25, -0.5], &mut output).unwrap();
    assert_eq!(output, [0.25, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let matrix = AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::mono(), &AudioSpeakerLayout::surround_5_1());
    let mut output = [99.0; 6];
    matrix.process(&[0.75], &mut output).unwrap();
    assert_eq!(output, [0.0, 0.0, 0.75, 0.0, 0.0, 0.0]);
}

#[test]
fn custom_matrix_handles_inversion_amplification_and_validates_before_writing() {
    let mut matrix = AudioChannelMixMatrix::new(2, 2, vec![0.0, -1.0, 2.0, 0.0]).unwrap();
    let mut output = [0.0; 4];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        matrix.process(&[1.0, 2.0, 3.0, 4.0], &mut output).unwrap();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(output, [-2.0, 2.0, -4.0, 6.0]);
    assert!(matrix.process(&[1.0; 3], &mut output).is_err());
    assert_eq!(output, [-2.0, 2.0, -4.0, 6.0]);
    assert!(matrix.set_gain(2, 0, 1.0).is_err());
    assert!(matrix.set_gain(0, 0, f32::NAN).is_err());
    assert_eq!(matrix.get_gain(0, 1), Some(-1.0));
    matrix.set_gain(0, 1, 0.5).unwrap();
    assert_eq!(matrix.get_gain(0, 1), Some(0.5));
    assert_eq!(matrix.get_gain(0, 2), None);
    assert!(AudioChannelMixMatrix::new(65, 1, vec![1.0; 65]).is_err());
    assert!(AudioChannelMixMatrix::new(2, 2, vec![1.0; 3]).is_err());
    assert!(AudioChannelMixMatrix::new(1, 1, vec![f32::INFINITY]).is_err());
}

#[test]
fn raw_gains_mix_every_frame_unless_they_form_a_square_identity() {
    let input = [1.0, 2.0, 3.0, 4.0];
    let mut output = [0.0; 4];
    AudioChannelMixMatrix::process_gains(2, 2, &[0.0, 1.0, 1.0, 0.0], &input, &mut output).unwrap();
    assert_eq!(output, [2.0, 1.0, 4.0, 3.0]);
    AudioChannelMixMatrix::process_gains(2, 2, &[1.0, 0.0, 0.0, 1.0], &input, &mut output).unwrap();
    assert_eq!(output, input);
    let mut wide = [9.0; 6];
    AudioChannelMixMatrix::process_gains(2, 3, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &input, &mut wide).unwrap();
    assert_eq!(wide, [1.0, 2.0, 0.0, 3.0, 4.0, 0.0]);
}

#[test]
fn raw_gains_are_validated_before_any_output_is_written() {
    let mut output = [9.0; 2];
    for (inputs, outputs, gains) in [
        (2, 2, &[1.0; 3][..]),
        (2, 2, &[1.0, 0.0, 0.0, f32::NAN][..]),
        (0, 2, &[][..]),
        (65, 1, &[1.0; 65][..]),
    ] {
        assert!(AudioChannelMixMatrix::process_gains(inputs, outputs, gains, &[1.0, 2.0], &mut output).is_err());
    }
    assert!(AudioChannelMixMatrix::process_gains(2, 2, &[1.0, 0.0, 0.0, 1.0], &[1.0; 3], &mut output).is_err());
    assert_eq!(output, [9.0; 2]);
}

#[test]
fn discrete_channels_copy_by_index_without_guessing_a_speaker_layout() {
    let matrix =
        AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::discrete(3).unwrap(), &AudioSpeakerLayout::stereo());
    let mut output = [0.0; 2];
    matrix.process(&[1.0, 2.0, 100.0], &mut output).unwrap();
    assert_eq!(output, [1.0, 2.0]);
    let matrix = AudioChannelMixMatrix::for_layouts(
        &AudioSpeakerLayout::stereo(),
        &AudioSpeakerLayout::discrete(64).unwrap(),
    );
    let mut output = [99.0; 64];
    matrix.process(&[1.0, 2.0], &mut output).unwrap();
    assert_eq!(&output[..2], &[1.0, 2.0]);
    assert!(output[2..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn identity_routing_tracks_live_gain_edits_and_survives_serialization() {
    for channels in [2, 12, 64] {
        let width = usize::from(channels);
        let layout = AudioSpeakerLayout::discrete(channels).unwrap();
        let mut matrix = AudioChannelMixMatrix::for_layouts(&layout, &layout);
        let input: Vec<_> = (0..width * 3).map(|index| (index as f32 - 15.0) * 0.125).collect();
        let mut output = vec![0.0; input.len()];
        for (diagonal, crossfeed) in [(1.0, 0.0), (0.25, -0.5), (0.25, 0.0), (1.0, 0.0)] {
            matrix.set_gain(0, 0, diagonal).unwrap();
            matrix.set_gain(0, width - 1, crossfeed).unwrap();
            let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                matrix.process(&input, &mut output).unwrap();
                for (source, destination) in input.chunks_exact(width).zip(output.chunks_exact_mut(width)) {
                    matrix.process_frame(source, destination);
                }
            });
            assert_eq!((memory.allocations, memory.deallocations), (0, 0));
            for (source, destination) in input.chunks_exact(width).zip(output.chunks_exact(width)) {
                assert_eq!(destination[0], source[0] * diagonal + source[width - 1] * crossfeed);
                assert_eq!(&destination[1..], &source[1..]);
            }
            let restored: AudioChannelMixMatrix = toml::from_str(&toml::to_string(&matrix).unwrap()).unwrap();
            assert_eq!(matrix, restored);
            let mut restored_output = vec![0.0; input.len()];
            restored.process(&input, &mut restored_output).unwrap();
            assert_eq!(output, restored_output);
        }
        output.fill(99.0);
        assert!(matrix.process(&input[..input.len() - 1], &mut output).is_err());
        assert!(output.iter().all(|value| *value == 99.0));
    }
}

#[test]
fn serialization_revalidates_layouts_and_matrices() {
    let layout = AudioSpeakerLayout::surround_7_1_4();
    let encoded = toml::to_string(&layout).unwrap();
    assert_eq!(toml::from_str::<AudioSpeakerLayout>(&encoded).unwrap(), layout);
    assert!(
        toml::from_str::<AudioSpeakerLayout>("kind = 'speakers'\nspeakers = ['front_left', 'front_left']").is_err()
    );
    let matrix = AudioChannelMixMatrix::for_layouts(&layout, &AudioSpeakerLayout::stereo());
    let encoded = toml::to_string(&matrix).unwrap();
    assert_eq!(toml::from_str::<AudioChannelMixMatrix>(&encoded).unwrap(), matrix);
    assert!(toml::from_str::<AudioChannelMixMatrix>("input_channels = 1\noutput_channels = 1\ngains = [nan]").is_err());
}

#[test]
fn height_and_rear_center_fold_into_the_nearest_available_speaker_layer() {
    use AudioSpeaker::*;
    let input = AudioSpeakerLayout::new(vec![TopFrontLeft, TopBackRight, BackCenter]).unwrap();
    let matrix = AudioChannelMixMatrix::for_layouts(&input, &AudioSpeakerLayout::surround_7_1());
    let mut output = [0.0; 8];
    matrix.process(&[2.0, 4.0, 8.0], &mut output).unwrap();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(output, [2.0 * half, 0.0, 0.0, 0.0, 8.0 * half, 12.0 * half, 0.0, 0.0]);
    let matrix = AudioChannelMixMatrix::for_layouts(&input, &AudioSpeakerLayout::stereo());
    let mut stereo = [0.0; 2];
    matrix.process(&[2.0, 4.0, 8.0], &mut stereo).unwrap();
    assert!((stereo[0] - (2.0 * half + 4.0)).abs() < 1e-5);
    assert!((stereo[1] - 6.0).abs() < 1e-5);
    let mut identity = [0.0; 12];
    let input = std::array::from_fn::<_, 12, _>(|index| index as f32 * 0.1);
    AudioChannelMixMatrix::for_layouts(
        &AudioSpeakerLayout::surround_7_1_4(),
        &AudioSpeakerLayout::surround_7_1_4(),
    )
    .process(&input, &mut identity)
    .unwrap();
    assert_eq!(identity, input);
}

#[test]
fn mono_and_quad_downmix_keep_their_defined_levels() {
    let mut output = [0.0; 1];
    AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::stereo(), &AudioSpeakerLayout::mono())
        .process(&[0.5, -0.25], &mut output)
        .unwrap();
    assert_eq!(output, [0.125]);
    AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::quad(), &AudioSpeakerLayout::mono())
        .process(&[1.0, 2.0, 3.0, 4.0], &mut output)
        .unwrap();
    assert_eq!(output, [2.5]);
    let mut stereo = [0.0; 2];
    AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::quad(), &AudioSpeakerLayout::stereo())
        .process(&[1.0, 2.0, 3.0, 4.0], &mut stereo)
        .unwrap();
    assert_eq!(stereo, [2.0, 3.0]);
}
