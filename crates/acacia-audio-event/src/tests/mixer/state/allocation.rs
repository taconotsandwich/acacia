use acacia_benchmark_support::counting_alloc::{measure_memory_operations, MemoryOperations};

const MATRIX_PHYSICAL_VOICES: u32 = 8;
const MATRIX_MAX_FRAMES: usize = 512;
const MATRIX_OUTPUT_CHANNELS: usize = 2;
const MATRIX_OUTPUT_RATE: u32 = 48_000;

fn assert_no_memory_operations(operations: MemoryOperations, context: &str) {
    assert_eq!(operations.allocations, 0, "{context} allocated");
    assert_eq!(operations.deallocations, 0, "{context} deallocated");
}

fn matrix_voice_command(
    id: u32,
    clip_data: Arc<[f32]>,
    source_rate: u32,
    source_channels: u16,
    playback_rate: f32,
) -> AudioCommand {
    AudioCommand::PlayVoice {
        voice_id: VoiceId(id),
        source: VoiceSource::Buffer,
        clip_data,
        clip_sample_rate: source_rate,
        clip_channels: source_channels,
        start: VoiceStart {
            monitor: Some(acacia_audio_mixer::voice::monitor::VoiceMonitor::default()),
            playback_rate,
            looping: true,
            ..VoiceStart::default()
        },
    }
}

#[test]
fn prepared_apply_and_render_have_no_allocations_or_deallocations_across_matrix() {
    let source_channels = [1_u16, 2, 6, 8];
    let source_rates = [22_050_u32, 44_100, 48_000, 96_000];
    let pitches = [0.25_f32, 1.0, 4.0];
    let callback_sizes = [64_usize, 512, 4_096];

    for channels in source_channels {
        for source_rate in source_rates {
            for playback_rate in pitches {
                let source_frames = (MATRIX_MAX_FRAMES as f64 * source_rate as f64
                    / MATRIX_OUTPUT_RATE as f64
                    * f64::from(playback_rate))
                .ceil() as usize;
                let clip_data: Arc<[f32]> =
                    vec![0.25; source_frames.max(1) * usize::from(channels)].into();

                for callback_frames in callback_sizes {
                    let config = AudioConfig {
                        physical_voices: MATRIX_PHYSICAL_VOICES,
                        ..AudioConfig::default()
                    };
                    let mut mixer = MixerEngine::new_from_config(&config);
                    mixer.prepare_render(
                        RenderLimits::new(MATRIX_MAX_FRAMES, MATRIX_OUTPUT_CHANNELS),
                        MATRIX_OUTPUT_RATE,
                    ).unwrap();
                    let mut output = vec![0.0; callback_frames * MATRIX_OUTPUT_CHANNELS];

                    for voice_index in 0..MATRIX_PHYSICAL_VOICES {
                        let command = matrix_voice_command(
                            voice_index,
                            Arc::clone(&clip_data),
                            source_rate,
                            channels,
                            playback_rate,
                        );
                        let apply_operations = measure_memory_operations(|| {
                            mixer.apply_command(command).unwrap();
                        });
                        assert_no_memory_operations(
                            apply_operations,
                            "prepared apply_command matrix case",
                        );

                        let render_operations = measure_memory_operations(|| {
                            mixer.render(
                                &mut output,
                                callback_frames,
                                MATRIX_OUTPUT_CHANNELS,
                                MATRIX_OUTPUT_RATE,
                            );
                        });
                        assert_no_memory_operations(
                            render_operations,
                            "prepared render matrix case",
                        );
                        assert_eq!(mixer.active_voices.len(), voice_index as usize + 1);
                    }
                }
            }
        }
    }
}

#[test]
fn configured_maximum_physical_voices_render_without_memory_operations() {
    let config = AudioConfig {
        physical_voices: 256,
        virtual_voices: 256,
        ..AudioConfig::default()
    };
    let physical_voices = config.physical_voices;
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.prepare_render(
        RenderLimits::new(MATRIX_MAX_FRAMES, MATRIX_OUTPUT_CHANNELS),
        MATRIX_OUTPUT_RATE,
    ).unwrap();
    let clip_data: Arc<[f32]> =
        vec![0.25; MATRIX_MAX_FRAMES * MATRIX_OUTPUT_CHANNELS].into();

    for voice_index in 0..physical_voices {
        let command = matrix_voice_command(
            voice_index,
            Arc::clone(&clip_data),
            MATRIX_OUTPUT_RATE,
            MATRIX_OUTPUT_CHANNELS as u16,
            1.0,
        );
        let operations = measure_memory_operations(|| mixer.apply_command(command).unwrap());
        assert_no_memory_operations(operations, "configured-limit apply_command");
    }
    assert_eq!(mixer.active_voices.len(), physical_voices as usize);

    let mut output = vec![0.0; 4_096 * MATRIX_OUTPUT_CHANNELS];
    let operations = measure_memory_operations(|| {
        mixer.render(
            &mut output,
            4_096,
            MATRIX_OUTPUT_CHANNELS,
            MATRIX_OUTPUT_RATE,
        );
    });
    assert_no_memory_operations(operations, "configured-limit chunked render");
}
