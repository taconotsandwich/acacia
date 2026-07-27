    #[test]
    fn apply_speed_of_sound_updates_field() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        assert!((mixer.speed_of_sound - config.speed_of_sound).abs() < 1e-6);
        mixer.apply_command(AudioCommand::SetSpeedOfSound { speed: 200.0 });
        assert!((mixer.speed_of_sound - 200.0).abs() < 1e-6);
    }

    #[test]
    fn play_scheduled_queues_and_dispatches() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![0.5f32; 960].into();

        // Schedule a voice to play at sample 1000
        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(42),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 1000,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert!(mixer.active_voices.is_empty());

        // Advance clock to 999 -- not yet due
        mixer.advance_clock(999);
        mixer.dispatch_scheduled();
        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert!(mixer.active_voices.is_empty());

        // Advance clock to 1000 -- now due
        mixer.advance_clock(1);
        mixer.dispatch_scheduled();
        assert!(mixer.scheduled_voices.is_empty());
        assert!(mixer.active_voices.contains_key(&VoiceId(42)));
    }

    #[test]
    fn play_scheduled_sorted_by_dsp_sample() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![0.5f32; 960].into();

        // Schedule out of order
        for (id, sample) in [(1u32, 3000u64), (2, 1000), (3, 2000)] {
            mixer.apply_command(AudioCommand::PlayScheduled {
                voice_id: VoiceId(id),
                source: VoiceSource::Buffer,
                bus: BusId(0),
                priority: 128,
                dsp_sample: sample,
                clip_data: clip.clone(),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start_frame: 0,
                fade_in_samples: 0,
                volume: 1.0,
                pitch: 1.0,
                pan: 0.0,
                looping: false,
                spatial: None,
            });
        }

        // Should be sorted ascending
        assert_eq!(mixer.scheduled_voices[0].dsp_sample, 1000);
        assert_eq!(mixer.scheduled_voices[1].dsp_sample, 2000);
        assert_eq!(mixer.scheduled_voices[2].dsp_sample, 3000);

        // Advance past 2000 -- two should dispatch
        mixer.advance_clock(2000);
        mixer.dispatch_scheduled();
        assert_eq!(mixer.scheduled_voices.len(), 1);
        assert_eq!(mixer.active_voices.len(), 2);
        assert!(mixer.active_voices.contains_key(&VoiceId(2)));
        assert!(mixer.active_voices.contains_key(&VoiceId(3)));
    }

    #[test]
    fn play_scheduled_dispatches_during_render() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);

        let clip: Arc<[f32]> = vec![1.0f32; 960].into();

        // Advance clock past scheduled time before render
        mixer.advance_clock(500);

        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(99),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 100, // already in the past
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        // render should dispatch scheduled voices
        let mut output = vec![0.0f32; 1024];
        mixer.render(&mut output, 512, 2, 48000);

        assert!(mixer.scheduled_voices.is_empty());
        assert!(mixer.active_voices.contains_key(&VoiceId(99)));
    }

    #[test]
    fn render_dispatches_all_due_scheduled_voices() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let clip: Arc<[f32]> = vec![1.0f32; 16].into();

        mixer.advance_clock(100);
        for id in 0..300u32 {
            mixer.apply_command(AudioCommand::PlayScheduled {
                voice_id: VoiceId(id),
                source: VoiceSource::Buffer,
                bus: BusId(0),
                priority: 128,
                dsp_sample: 100,
                clip_data: clip.clone(),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start_frame: 0,
                fade_in_samples: 0,
                volume: 1.0,
                pitch: 1.0,
                pan: 0.0,
                looping: false,
                spatial: None,
            });
        }

        let mut output = vec![0.0f32; 64];
        mixer.render(&mut output, 32, 2, 48000);

        assert!(mixer.scheduled_voices.is_empty());
        assert_eq!(mixer.active_voices.len(), 300);
    }

    #[test]
    fn render_resizes_bus_buffers_to_callback_sample_count() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig {
            buffer_size: 8,
            ..Default::default()
        };
        let mut mixer = AudioMixerState::new_from_config(&config);

        let frames = 32usize;
        let channels = 2usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(7),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        assert!(mixer
            .buses
            .iter()
            .all(|bus| bus.mix_buffer.len() == frames * channels));
        assert!(
            output[config.buffer_size as usize * channels..]
                .iter()
                .any(|&sample| sample != 0.0),
            "samples beyond the configured startup buffer must be rendered"
        );
    }

    #[test]
    fn render_matches_non_stereo_callback_sample_count() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig {
            buffer_size: 4,
            ..Default::default()
        };
        let mut mixer = AudioMixerState::new_from_config(&config);

        let frames = 16usize;
        let channels = 6usize;
        let clip: Arc<[f32]> = vec![0.5f32; frames].into();
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(17),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        assert!(mixer
            .buses
            .iter()
            .all(|bus| bus.mix_buffer.len() == frames * channels));
        assert!(
            output.iter().all(|&sample| sample != 0.0),
            "mono input should be expanded to the full callback channel count"
        );
    }

    #[test]
    fn non_stereo_fade_advances_once_per_frame() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 4usize;
        let channels = 6usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(23),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial: None,
        });
        mixer.apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(23),
            fade_ms: 1,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.render(&mut output, frames, channels, 48000);

        for frame in output.chunks_exact(channels) {
            let first = frame[0];
            assert!(
                frame.iter().all(|sample| (*sample - first).abs() < 1e-6),
                "all channels in one frame should share the same fade gain"
            );
        }
    }

    #[test]
    fn warmed_render_reuses_scratch_capacity() {
        use crate::voice::source::VoiceSource;

        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 512usize;
        let channels = 6usize;
        let output_rate = 48000u32;
        let active_clip: Arc<[f32]> = vec![0.25f32; 8192].into();
        let scheduled_clip: Arc<[f32]> = vec![0.5f32; 8192].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(8),
            source: VoiceSource::Buffer,
            bus: BusId(1),
            priority: 128,
            clip_data: active_clip,
            clip_sample_rate: 96000,
            clip_channels: 2,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: true,
            spatial: None,
        });

        mixer.advance_clock(128);
        mixer.apply_command(AudioCommand::PlayScheduled {
            voice_id: VoiceId(9),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            dsp_sample: 64,
            clip_data: scheduled_clip,
            clip_sample_rate: 22050,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 0.5,
            pan: 0.0,
            looping: true,
            spatial: None,
        });

        let mut output = vec![0.0f32; frames * channels];
        mixer.prepare_render(frames, channels, output_rate, 8);
        let before = mixer.render_scratch_stats();

        // This proves the warmed shape is allocation-stable at the container
        // capacity level. It does not make the remaining HashMap mixer design
        // hard-realtime safe when new, larger voice shapes arrive after warmup.
        mixer.render(&mut output, frames, channels, output_rate);
        let after = mixer.render_scratch_stats();

        assert_eq!(
            before, after,
            "prepared render should not grow scratch, bus, or voice container capacities"
        );
        assert!(mixer.active_voices.contains_key(&VoiceId(9)));
        assert!(output.iter().any(|&sample| sample != 0.0));
    }

    #[test]
    fn warmed_render_has_zero_allocations_and_exact_buffer_contract() {
        use crate::test_allocation::measure_allocations;
        use crate::voice::source::VoiceSource;

        const FRAMES: usize = 4;
        const CHANNELS: usize = 1;
        const SAMPLE_RATE: u32 = 48_000;
        const SENTINEL: f32 = 12_345.0;

        let mut mixer = AudioMixerState::new_from_config(&AudioConfig::default());
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(41),
            source: VoiceSource::Buffer,
            bus: BusId(0),
            priority: 128,
            clip_data: Arc::from([0.25f32, -0.5, 0.75, -1.0]),
            clip_sample_rate: SAMPLE_RATE,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 0.5,
            pitch: 1.0,
            pan: 0.0,
            looping: true,
            spatial: None,
        });
        mixer.prepare_render(FRAMES, CHANNELS, SAMPLE_RATE, 1);

        let mut output = [SENTINEL; FRAMES + 3];
        mixer.render(&mut output, FRAMES, CHANNELS, SAMPLE_RATE);
        assert_eq!(
            output,
            [0.125, -0.25, 0.375, -0.5, 0.0, 0.0, 0.0],
            "warmup must produce the exact reference samples and clear the sentinel tail"
        );

        output.fill(SENTINEL);
        let allocation_count =
            measure_allocations(|| mixer.render(&mut output, FRAMES, CHANNELS, SAMPLE_RATE));

        assert_eq!(
            allocation_count, 0,
            "the prepared steady-state audio callback must not allocate"
        );
        assert_eq!(
            output,
            [0.125, -0.25, 0.375, -0.5, 0.0, 0.0, 0.0],
            "the warmed callback must reproduce every sample and clear every sentinel tail slot"
        );

        let mut stale_tail = output;
        stale_tail[FRAMES] = SENTINEL;
        assert_ne!(
            stale_tail, output,
            "the exact buffer oracle must detect one stale tail sample"
        );
    }
