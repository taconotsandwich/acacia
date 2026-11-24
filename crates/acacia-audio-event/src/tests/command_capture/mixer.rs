use super::*;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCapture;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::clock::AutomationCurve;
use acacia_audio_mixer::clock::AutomationPoint;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedMixerCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::config::SendTap;
use acacia_audio_mixer::config::VcaConfig;
use acacia_audio_mixer::mixer::RenderLimits;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationInternal;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationState;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_spatial::reverb_zone::ReverbZone;

fn config() -> AudioConfig {
    AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![
            BusConfig {
                name: "Dry".into(),
                id: Some(41),
                ..Default::default()
            },
            BusConfig {
                name: "Room".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

fn play(run: &mut Run) -> VoiceId {
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                bus: BusId(41),
                looping: true,
                ..Default::default()
            },
        )
        .unwrap()
}

fn finish(mut run: Run, capture: AudioCommandCapture) -> AudioCommandCaptureLog {
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let expected = std::mem::take(&mut run.samples);
    assert!(expected.iter().any(|value| value.abs() > 0.001));
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 13, 333]), expected);
    assert_eq!(replay(log.clone(), &[4096]), expected);
    log
}

#[test]
fn command_capture_replays_bus_graph_replacement_with_prepared_effects_fades_and_routing() {
    let config = config();
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    mixer.set_latency_compensation(31).unwrap();
    play(&mut run);
    run.render(97);
    assert_eq!(
        mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );

    let mut replacement = config;
    replacement.buses[0].parent = Some("Room".into());
    replacement.buses[0].vca = Some("Music".into());
    replacement.vcas.push(VcaConfig {
        name: "Music".into(),
        volume_db: -2.5,
    });
    replacement.buses[1].effects.push(DspEffectConfig::Tremolo {
        rate_hz: 77.0,
        depth: 0.8,
    });
    let mut graph = BusGraph::from_config(
        &replacement,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    graph.buses[1].volume = 0.713;
    graph.buses[1].fade = acacia_audio_mixer::voice::fade::state::FadeState::new_transition(
        0.25,
        0.713,
        37,
        FadeShape::Linear,
    );
    graph.vcas[0].fade = acacia_audio_mixer::voice::fade::state::FadeState::new_transition(
        0.1,
        0.7,
        29,
        FadeShape::Linear,
    );
    graph.buses[2].effects.bypass[0] = true;
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph })
        .unwrap();
    run.render(43);
    assert_eq!(
        mixer.latency_compensation().state,
        LatencyCompensationState::Disabled
    );
    run.audio
        .try_send(AudioCommand::SetBusEffectBypass {
            bus: BusId(9),
            slot: 0,
            bypass: false,
        })
        .unwrap();
    run.audio
        .try_send(AudioCommand::SetVcaVolume {
            vca: 0,
            volume: 0.2,
            fade: Fade::NONE,
        })
        .unwrap();
    run.render(159);
    for (frames, rate) in [(65, 48000), (64, 44100)] {
        replacement.sample_rate = rate;
        replacement.master.volume_db = -60.0;
        let graph = BusGraph::from_config(
            &replacement,
            &RenderLimits::new(frames, 2),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        run.audio
            .try_send(AudioCommand::SetBusGraph { graph })
            .unwrap();
        run.render(27);
        assert!(run.mixer.graph.buses[0].volume > 0.9);
    }
    let log = finish(run, capture);
    assert_eq!(log.status.rejected, 0);
}

#[test]
fn command_capture_replays_compensation_budget_changes_and_format_mismatches() {
    let mut config = config();
    config.buses[1].effects.push(DspEffectConfig::Limiter {
        ceiling_db: 0.0,
        lookahead_ms: 0.25,
        release_ms: 0.0,
    });
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    mixer.set_latency_compensation(32).unwrap();
    let voice = play(&mut run);
    run.audio
        .set_send(voice, BusId(9), 0.4, SendTap::PostFader)
        .unwrap();
    run.render(96);
    assert!(run.samples[..64].iter().all(|sample| *sample == 0.0));
    assert_eq!(
        mixer.latency_compensation().state,
        LatencyCompensationState::Active
    );
    mixer.set_latency_compensation(2).unwrap();
    run.render(11);
    assert_eq!(
        mixer.latency_compensation().state,
        LatencyCompensationState::BudgetExceeded
    );
    let layout = acacia_audio_mixer::mixer::topology::GraphLayout::from_config(
        &config,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    for (speakers, rate) in [
        (SpeakerLayout::mono(), 48000),
        (SpeakerLayout::stereo(), 44100),
    ] {
        let compensation = acacia_audio_mixer::mixer::compensation::LatencyCompensation::new(
            32,
            &speakers,
            64,
            rate,
            4,
            &layout,
            &run.audio.memory(),
        )
        .unwrap();
        let meter = std::sync::Arc::clone(&compensation.meter);
        run.audio
            .try_send(AudioCommand::SetLatencyCompensation {
                compensation: Some(compensation),
            })
            .unwrap();
        run.render(31);
        assert_eq!(meter.read().state, LatencyCompensationState::FormatMismatch);
    }
    mixer.set_latency_compensation(0).unwrap();
    run.render(13);
    mixer.set_latency_compensation(43).unwrap();
    run.render(73);
    finish(run, capture);
}

#[test]
fn command_capture_replays_reverb_return_slot_reuse_and_retired_fades() {
    let mut config = config();
    config.buses[0].volume_db = -80.0;
    for index in 0..8 {
        config.buses.push(BusConfig {
            name: format!("Return{index}"),
            id: Some(100 + index),
            ..Default::default()
        });
    }
    let mut run = Run::configured(config);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = play(&mut run);
    run.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: glam::Vec3::ZERO,
            source_rotation: None,
        })
        .unwrap();
    run.audio
        .set_send(voice, BusId(9), 0.1, SendTap::PostFader)
        .unwrap();
    let mut zones = Vec::new();
    for index in 0..8 {
        zones.push(
            run.audio
                .add_reverb_zone(ReverbZone {
                    bus: BusId(100 + index),
                    fade_seconds: (index + 1) as f32 / 48000.0,
                    priority: index as i32 % 3,
                    level: 0.2,
                    ..Default::default()
                })
                .unwrap(),
        );
    }
    run.render(21);
    for zone in zones {
        run.audio.remove_reverb_zone(zone).unwrap();
        run.render(3);
    }
    let zone = run
        .audio
        .add_reverb_zone(ReverbZone {
            bus: BusId(9),
            fade_seconds: 0.002,
            level: 0.7,
            ..Default::default()
        })
        .unwrap();
    run.render(5);
    run.audio.pause(voice).unwrap();
    run.render(19);
    run.audio.resume(voice).unwrap();
    run.render(17);
    run.audio.remove_reverb_zone(zone).unwrap();
    run.render(111);
    let log = finish(run, capture);
    let final_zones = log
        .commands
        .iter()
        .rev()
        .find_map(|record| match &record.command {
            RecordedAudioCommand::Mixer { command } => match command.as_ref() {
                RecordedMixerCommand::SetReverbZones { zones } => Some(zones),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert!(final_zones.zones.is_empty());
    assert_eq!(final_zones.buses[0], Some(BusId(9)));
    assert_eq!(final_zones.fades[0], 0.002);
}

#[test]
fn command_capture_rejects_malformed_mixer_resource_recipes_before_render() {
    let config = config();
    let mut run = Run::configured(config.clone());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph })
        .unwrap();
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    mixer.set_latency_compensation(32).unwrap();
    run.audio
        .add_reverb_zone(ReverbZone {
            bus: BusId(9),
            ..Default::default()
        })
        .unwrap();
    play(&mut run);
    run.render(67);
    let log = finish(run, capture);
    for fault in 0..9 {
        let mut malformed = log.clone();
        let RecordedAudioCommand::Mixer { command: graph } = &mut malformed.commands[0].command
        else {
            panic!()
        };
        let RecordedMixerCommand::SetBusGraph { graph } = graph.as_mut() else {
            panic!()
        };
        match fault {
            0 => graph.limits.max_frames = usize::MAX,
            1 => {
                graph.buses.pop();
            }
            2 => graph.config.buses[0].parent = Some("Dry".into()),
            _ => {}
        }
        let RecordedAudioCommand::Mixer { command } = &mut malformed.commands[1].command else {
            panic!()
        };
        let RecordedMixerCommand::SetLatencyCompensation {
            compensation: Some(compensation),
        } = command.as_mut()
        else {
            panic!()
        };
        match fault {
            3 => compensation.frames = u32::MAX,
            4 => compensation.buses = usize::MAX,
            5 => compensation.send_slots = 0,
            _ => {}
        }
        let RecordedAudioCommand::Mixer { command } = &mut malformed.commands[2].command else {
            panic!()
        };
        let RecordedMixerCommand::SetReverbZones { zones } = command.as_mut() else {
            panic!()
        };
        match fault {
            6 => zones.buses.fill(None),
            7 => zones.buses[1] = zones.buses[0],
            8 => zones.fades[0] = f32::NAN,
            _ => {}
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_replays_processed_bus_graphs() {
    let config = config();
    let mut run = Run::configured(config.clone());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    play(&mut run);
    run.render(17);
    let replacement = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let processed = std::mem::replace(&mut run.mixer.graph, replacement);
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph: processed })
        .unwrap();
    run.render(31);
    finish(run, capture);
}

#[test]
fn command_capture_does_not_drop_automation_embedded_in_a_replacement_graph() {
    let mut run = Run::configured(config());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let mut config = config();
    config
        .master
        .effects
        .push(DspEffectConfig::Gain { gain_db: 0.0 });
    let mut graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut curve = AutomationCurve::new(
        &[
            AutomationPoint {
                dsp_sample: 0,
                value: -30.0,
                shape: FadeShape::Linear,
            },
            AutomationPoint {
                dsp_sample: 64,
                value: -3.0,
                shape: FadeShape::Linear,
            },
        ],
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    graph.buses[0].effects.slots[0]
        .as_mut()
        .unwrap()
        .replace_automation(0, &mut curve);
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph })
        .unwrap();
    play(&mut run);
    run.render(67);
    finish(run, capture);
}

#[test]
fn command_capture_bounds_large_mixer_resources_without_suppressing_installation() {
    let mut run = Run::configured(config());
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_payload_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let mut config = config();
    config.master.volume_db = -20.0;
    config.buses[0].name = "a".repeat(2048);
    let graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph })
        .unwrap();
    run.render(1);
    capture.stop();
    assert!((run.mixer.graph.buses[0].volume - 0.1).abs() < 1e-6);
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 1);
    assert!(log.status.payload_bytes <= 256);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}
