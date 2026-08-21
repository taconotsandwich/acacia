    use super::*;
    use crate::spatial::attenuation::AttenuationModel;
    use crate::voice::source::VoiceSource;
    use glam::Vec3;

    fn apply_test_voice(
        mixer: &mut AudioMixerState,
        voice_id: u32,
        bus: BusId,
        clip: Arc<[f32]>,
        spatial: Option<SpatialParams>,
    ) {
        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(voice_id),
            source: VoiceSource::Buffer,
            bus,
            priority: 128,
            clip_data: clip,
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start_frame: 0,
            fade_in_samples: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            looping: false,
            spatial,
        });
    }

    fn render_test_clip(
        bus: BusId,
        bus_volume: Option<f32>,
        muted: bool,
        spatial: Option<SpatialParams>,
    ) -> Vec<f32> {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 8usize;
        let clip: Arc<[f32]> = vec![0.5f32; frames].into();
        apply_test_voice(&mut mixer, 1, bus, clip, spatial);
        if let Some(volume) = bus_volume {
            mixer.apply_command(AudioCommand::SetBusVolume {
                bus_id: bus,
                volume,
                fade_ms: 0,
            });
        }
        if muted {
            mixer.apply_command(AudioCommand::SetBusMute {
                bus_id: bus,
                muted: true,
            });
        }

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48_000);
        output
    }

    fn peak_abs(samples: &[f32]) -> f32 {
        samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max)
    }

    fn stereo_energy(samples: &[f32]) -> (f32, f32) {
        samples
            .chunks_exact(2)
            .fold((0.0, 0.0), |(left, right), frame| {
                (left + frame[0] * frame[0], right + frame[1] * frame[1])
            })
    }

    #[test]
    fn new_from_default_config_has_five_buses() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses.len(), 5); // master + 4 sub-buses
    }

    #[test]
    fn master_bus_is_first() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses[0].id, BusId(0));
        assert_eq!(mixer.buses[0].name, "Master");
        assert!(mixer.buses[0].parent.is_none());
    }

    #[test]
    fn sub_buses_have_correct_parent() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        for bus in &mixer.buses[1..] {
            assert_eq!(bus.parent, Some(BusId(0)));
        }
    }

    #[test]
    fn master_bus_children_match_sub_buses() {
        let config = AudioConfig::default();
        let mixer = AudioMixerState::new_from_config(&config);
        assert_eq!(mixer.buses[0].children.len(), 4);
        assert_eq!(mixer.buses[0].children, mixer.sub_bus_ids);
    }

    #[test]
    fn apply_bus_mute() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let sfx_id = BusId(2); // "SFX" bus
        assert!(!mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);

        mixer.apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: true,
        });
        assert!(mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);

        mixer.apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: false,
        });
        assert!(!mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);
    }

    #[test]
    fn apply_bus_volume() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetBusVolume {
            bus_id: BusId(1),
            volume: 0.5,
            fade_ms: 0,
        });
        let bus = mixer.buses.iter().find(|b| b.id == BusId(1)).unwrap();
        assert!((bus.volume - 0.5).abs() < 1e-6);
    }

    #[test]
    fn apply_listener_state() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetListenerState {
            position: Vec3::new(1.0, 2.0, 3.0),
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            velocity: Vec3::new(0.0, 0.0, -5.0),
        });
        assert_eq!(mixer.listener.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(mixer.listener.velocity, Vec3::new(0.0, 0.0, -5.0));
    }

    #[test]
    fn apply_master_volume() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        mixer.apply_command(AudioCommand::SetMasterVolume { volume: 0.75 });
        assert!((mixer.master_volume - 0.75).abs() < 1e-6);
    }

    #[test]
    fn apply_clock_pause() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        assert!(!mixer.clock.is_paused());
        mixer.apply_command(AudioCommand::SetDspClockPause { paused: true });
        assert!(mixer.clock.is_paused());
    }

    #[test]
    fn render_zero_fills() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let mut output = vec![1.0f32; 1024];
        mixer.render(&mut output, 512, 2, 48000);
        assert!(output.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn render_play_voice_writes_non_silent_pcm() {
        let output = render_test_clip(BusId(0), None, false, None);

        assert!(
            output.iter().any(|sample| sample.abs() > 0.0),
            "a play command should render non-silent PCM"
        );
    }

    #[test]
    fn render_bus_volume_scales_pcm() {
        let full = render_test_clip(BusId(1), Some(1.0), false, None);
        let quiet = render_test_clip(BusId(1), Some(0.25), false, None);

        assert!(peak_abs(&full) > peak_abs(&quiet) * 3.5);
    }

    #[test]
    fn render_bus_mute_silences_pcm() {
        let output = render_test_clip(BusId(1), Some(1.0), true, None);

        assert!(
            output.iter().all(|sample| sample.abs() == 0.0),
            "muting the routed bus should silence the rendered output"
        );
    }

    #[test]
    fn render_spatial_position_biases_stereo_energy() {
        let output = render_test_clip(
            BusId(0),
            None,
            false,
            Some(SpatialParams {
                position: Vec3::X,
                min_distance: 0.1,
                max_distance: 100.0,
                ..Default::default()
            }),
        );
        let (left, right) = stereo_energy(&output);

        // The default listener faces +Z with up +Y, so its right axis
        // (forward x up) is -X; a +X-positioned voice is therefore to the
        // listener's left and must bias the left output.
        assert!(
            left > right,
            "a +X-positioned voice should bias left output for a +Z-facing listener"
        );
    }

    #[test]
    fn spatial_voice_pan_biases_rendered_channels() {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 4usize;
        let clip: Arc<[f32]> = vec![1.0f32; frames].into();

        mixer.apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(31),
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
            pan: 1.0,
            looping: false,
            spatial: Some(SpatialParams {
                position: Vec3::NEG_Z,
                ..Default::default()
            }),
        });

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48000);

        for frame in output.chunks_exact(2) {
            assert!(frame[0].abs() < 1e-6);
            assert!(frame[1] > 0.0);
        }
    }

    fn spatial_with_velocity(velocity: Vec3) -> SpatialParams {
        SpatialParams {
            position: Vec3::new(100.0, 0.0, 0.0),
            velocity,
            min_distance: 0.1,
            max_distance: 1000.0,
            attenuation_model: AttenuationModel::Linear,
        }
    }

    /// Render one callback against a spatial voice with the given source
    /// velocity and return how many source frames it consumed.
    fn source_frames_consumed_for_velocity(velocity: Vec3) -> usize {
        let config = AudioConfig::default();
        let mut mixer = AudioMixerState::new_from_config(&config);
        let frames = 64usize;
        // Clip long enough that consumption is bounded by `frames`, not length.
        let clip: Arc<[f32]> = vec![0.5f32; frames * 8].into();
        apply_test_voice(
            &mut mixer,
            1,
            BusId(0),
            clip,
            Some(spatial_with_velocity(velocity)),
        );

        let mut output = vec![0.0f32; frames * 2];
        mixer.render(&mut output, frames, 2, 48_000);

        mixer.active_voices[&VoiceId(1)].playback_position
    }

    #[test]
    fn doppler_approaching_source_consumes_more_source_frames() {
        // Source at (100,0,0) moving toward the listener at the origin. The
        // doppler shift raises the effective pitch, so more source frames are
        // consumed in a single callback than at rest.
        let at_rest = source_frames_consumed_for_velocity(Vec3::ZERO);
        let approaching = source_frames_consumed_for_velocity(Vec3::new(-100.0, 0.0, 0.0));

        assert!(
            approaching > at_rest,
            "approaching source should consume more source frames (approaching={approaching}, at_rest={at_rest})"
        );
    }

    #[test]
    fn doppler_receding_source_consumes_fewer_source_frames() {
        let at_rest = source_frames_consumed_for_velocity(Vec3::ZERO);
        let receding = source_frames_consumed_for_velocity(Vec3::new(100.0, 0.0, 0.0));

        assert!(
            receding < at_rest,
            "receding source should consume fewer source frames (receding={receding}, at_rest={at_rest})"
        );
    }
