use super::*;

#[test]
fn upper_channels_feed_the_reverb_network_and_receive_its_wet_tail() {
    for channels in [12, acacia_audio_core::MAX_AUDIO_CHANNELS] {
        let mut effect = Reverb::new(
            channels,
            SAMPLE_RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        effect.set_param(Reverb::MIX, 1.0.into());
        effect.set_param(Reverb::PRE_DELAY_MS, 0.0.into());
        effect.set_param(Reverb::ROOM_SIZE, 0.0.into());
        let mut samples = vec![0.0; 4096 * channels];
        samples[channels - 1] = 1.0;
        let memory = measure_memory_operations(|| {
            effect.process(&mut samples, 4096, channels, SAMPLE_RATE, None)
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert_eq!(&samples[..channels], vec![0.0; channels]);
        for channel in [0, channels - 1] {
            assert!(
                samples
                    .chunks_exact(channels)
                    .any(|frame| frame[channel].abs() > 0.001)
            );
        }
        effect.reset();
        samples.fill(0.0);
        effect.process(&mut samples, 4096, channels, SAMPLE_RATE, None);
        assert!(samples.iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn effects_process_all_wide_channels_without_allocations_or_callback_partition_changes() {
    for channels in [12, acacia_audio_core::MAX_AUDIO_CHANNELS] {
        for tag in CONFIG_TAGS {
            let config: DspEffectConfig = toml::from_str(&format!("type = \"{tag}\"")).unwrap();
            let frames = if matches!(*tag, "PitchShift" | "Harmonizer") {
                4096
            } else {
                1024
            };
            let mut whole = config
                .build(
                    frames,
                    channels,
                    SAMPLE_RATE,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
            let mut chunked = config
                .build(
                    frames,
                    channels,
                    SAMPLE_RATE,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap();
            if *tag == "PitchShift" {
                whole.set_param(PitchShift::SEMITONES, 7.0.into());
                chunked.set_param(PitchShift::SEMITONES, 7.0.into());
            }
            let input: Vec<_> = (0..frames)
                .flat_map(|frame| {
                    (0..channels).map(move |channel| {
                        if frame == 0 {
                            f32::NAN
                        } else {
                            (frame as f32 * 0.031 + channel as f32 * 0.013).sin() * 0.5
                        }
                    })
                })
                .collect();
            let mut expected = input.clone();
            let mut actual = input;
            let memory = measure_memory_operations(|| {
                whole.process(&mut expected, frames, channels, SAMPLE_RATE, None);
                for chunk in actual.chunks_mut(97 * channels) {
                    chunked.process(chunk, chunk.len() / channels, channels, SAMPLE_RATE, None);
                }
            });
            assert_eq!(
                (memory.allocations, memory.deallocations),
                (0, 0),
                "{tag} with {channels} channels"
            );
            assert!(
                actual.iter().all(|value| value.is_finite()),
                "{tag} left unprocessed channels"
            );
            assert_eq!(actual, expected, "{tag} with {channels} channels");
            assert!(
                actual
                    .chunks_exact(channels)
                    .any(|frame| frame[channels - 1].abs() > 1e-5),
                "{tag} produced no last-channel audio"
            );
        }
    }
}

#[test]
fn wide_biquads_and_delay_lines_keep_each_channel_independent() {
    let channels = acacia_audio_core::MAX_AUDIO_CHANNELS;
    for tag in [
        "LowPass",
        "HighPass",
        "BandPass",
        "Notch",
        "Phaser",
        "Bitcrusher",
        "Delay",
    ] {
        let config: DspEffectConfig = toml::from_str(&format!("type = \"{tag}\"")).unwrap();
        let mut mono = config
            .build(
                1024,
                1,
                SAMPLE_RATE,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
        let mut wide = config
            .build(
                1024,
                channels,
                SAMPLE_RATE,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
        let mut expected: Vec<_> = (0..1024)
            .map(|frame| (frame as f32 * 0.03).sin() * 0.5)
            .collect();
        let mut actual = vec![0.0; 1024 * channels];
        for (frame, value) in actual.chunks_exact_mut(channels).zip(&expected) {
            frame[channels - 1] = *value;
        }
        mono.process(&mut expected, 1024, 1, SAMPLE_RATE, None);
        wide.process(&mut actual, 1024, channels, SAMPLE_RATE, None);
        for (frame, expected) in actual.chunks_exact(channels).zip(expected) {
            assert_eq!(frame[channels - 1], expected, "{tag}");
            assert!(
                frame[..channels - 1].iter().all(|value| *value == 0.0),
                "{tag} leaked between channels"
            );
        }
    }
}
