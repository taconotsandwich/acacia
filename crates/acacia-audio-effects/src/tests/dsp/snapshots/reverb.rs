use super::*;

#[test]
fn processor_snapshots_keep_reverb_pre_delay_and_feedback_after_rate_changes() {
    for channels in [1, 2, 8, 64] {
        let mut original =
            Reverb::new(channels, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
        original.set_param(Reverb::PRE_DELAY_MS, 3.0.into());
        original.set_param(Reverb::MIX, 1.0.into());
        original.process(&mut signal(297, channels), 297, channels, 2000, None);
        let bytes = save(&original);
        let mut restored =
            Reverb::new(channels, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
        restored.restore_snapshot(&bytes).unwrap();
        let mut expected = vec![0.0; 171 * channels];
        let mut actual = expected.clone();
        original.process(&mut expected, 171, channels, 2000, None);
        restored.process(&mut actual, 171, channels, 2000, None);
        assert!(actual.iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(actual, expected);
        assert_eq!(save(&restored), save(&original));
    }
}

#[cfg(feature = "convolution")]
#[test]
fn processor_snapshots_keep_partial_convolution_partitions_and_impulse_coefficients() {
    for frames in [1usize, 7, 64] {
        for channels in [1, 2, 8] {
            for impulse_channels in
                [1, channels]
                    .into_iter()
                    .take(if channels == 1 { 1 } else { 2 })
            {
                let impulse = signal(frames.next_power_of_two() * 3 + 7, impulse_channels);
                let mut original = ConvolutionReverb::new(
                    frames,
                    channels,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
                original
                    .set_impulse_response(&impulse, impulse_channels)
                    .unwrap();
                original.set_param(ConvolutionReverb::MIX, 1.0.into());
                for frames in [3, 11, 47] {
                    original.process(&mut signal(frames, channels), frames, channels, 48000, None);
                }
                let bytes = save(&original);
                let mut restored = ConvolutionReverb::new(
                    frames,
                    channels,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
                // Same preparation sizes, different coefficients: restoration
                // must keep the captured impulse spectrum, not recompute it.
                restored
                    .set_impulse_response(&vec![0.0; impulse.len()], impulse_channels)
                    .unwrap();
                restored.restore_snapshot(&bytes).unwrap();
                assert_eq!(save(&restored), bytes);
                let mut audible = false;
                for frames in [1, 7, 128] {
                    let mut expected = vec![0.0; frames * channels];
                    let mut actual = expected.clone();
                    original.process(&mut expected, frames, channels, 48000, None);
                    restored.process(&mut actual, frames, channels, 48000, None);
                    audible |= actual.iter().any(|sample| sample.abs() > 0.001);
                    assert_eq!(actual, expected);
                }
                assert!(audible);
                assert_eq!(save(&restored), save(&original));
            }
        }
    }
}
