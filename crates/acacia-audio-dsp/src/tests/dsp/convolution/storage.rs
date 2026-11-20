use super::*;

#[test]
fn stored_spectra_have_only_the_nonredundant_bins() {
    for max_frames in [1_usize, 3, 96, 256] {
        let partition_size = max_frames.next_power_of_two();
        let fft_size = 2 * partition_size;
        let bins = fft_size / 2 + 1;
        for (channels, ir_channels) in [(1, 1), (2, 1), (2, 2)] {
            let mut effect = ConvolutionReverb::new(
                max_frames,
                channels,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            for ir_frames in [1, 3 * partition_size + 1, partition_size] {
                let impulse_response = vec![0.25; ir_frames * ir_channels];
                effect
                    .set_impulse_response(&impulse_response, ir_channels)
                    .unwrap();
                let partitions = ir_frames.div_ceil(partition_size);

                assert_eq!(effect.spectrum.len(), bins);
                assert_eq!(effect.ir_partitions.len(), ir_channels * partitions * bins);
                assert_eq!(effect.input_fdl.len(), channels * partitions * bins);
                assert_eq!(effect.time.len(), fft_size);
                assert_eq!(effect.time_windows.len(), channels * fft_size);
                assert_eq!(
                    effect.scratch.len(),
                    effect
                        .fft
                        .get_scratch_len()
                        .max(effect.ifft.get_scratch_len())
                );
                assert_eq!(
                    std::mem::size_of_val(&*effect.ir_partitions),
                    ir_channels * partitions * bins * std::mem::size_of::<Complex<f32>>()
                );
                assert_eq!(
                    std::mem::size_of_val(&*effect.input_fdl),
                    channels * partitions * bins * std::mem::size_of::<Complex<f32>>()
                );
            }
        }
    }
}
