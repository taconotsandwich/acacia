use super::*;
use crate::command_capture::AudioCommandCapture;
use crate::command_capture::AudioCommandCaptureLog;
use crate::command_capture::AudioCommandReplay;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::AudioScheduledTime;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::reverb_snapshot::{RecordedAudioRoomSend3D, RecordedAudioSendPayload};
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::hrtf::AudioSpatializer;
use acacia_audio_spatial::{
    AudioGeometryDimension, MAX_REVERB_BUSES, PreparedAudioReverbZones, RecordedAudioReverbZones,
    spatial::listeners::AudioListener, spatial::listeners::AudioListenerBlend,
    spatial::listeners::AudioListenerSelection, spatial::listeners::ListenerZoneFilter,
    spatial::occlusion::AudioOcclusion,
};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{PlacedZone3D, ZoneLayerMask};

use acacia_audio_mixer::state::options::AudioPlayOptions;

fn voice(run: &mut Run, volume: f32, at: Option<AudioScheduledTime>) -> AudioVoiceId {
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                volume,
                looping: true,
                start_at: at,
                ..Default::default()
            },
        )
        .unwrap()
}

pub(super) fn finish(mut run: Run, capture: AudioCommandCapture) -> AudioCommandCaptureLog {
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(log.status.checkpoint_bytes > 0);
    assert_eq!(log.status.missed_commands, 0);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 17, 113]), expected);
    assert_eq!(replay(log.clone(), &[2048]), expected);
    log
}

#[test]
fn command_capture_checkpoint_includes_prior_queued_controls_and_records_without_new_commands() {
    let mut run = Run::new();
    voice(&mut run, 0.7, None);
    run.render(117);
    run.audio.set_master_volume(0.37).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    assert_eq!(capture.snapshot().status.checkpoint, AudioCheckpointStatus::Pending);
    run.samples.clear();
    run.render(19);
    run.render(113);
    let log = finish(run, capture);
    assert!(log.commands.is_empty());
    let state = log.checkpoint.unwrap();
    assert_eq!(state.master_volume, 0.37);
    assert_eq!(state.position.render_frame, 117);
    assert_eq!(state.position.render_block, 1);
    assert_eq!(state.position.order, 2);
    assert_eq!(log.render_blocks[0].render_frame, 117);
}

#[test]
fn command_capture_checkpoint_orders_start_against_concurrent_producers() {
    let mut run = Run::new();
    voice(&mut run, 0.7, None);
    run.render(17);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(5));
    let capture = std::thread::scope(|scope| {
        for producer in 0..4 {
            let sink = run.audio.command_sink();
            let ready = std::sync::Arc::clone(&barrier);
            scope.spawn(move || {
                ready.wait();
                for step in 0..16 {
                    sink.send(AudioCommand::SetMasterVolume {
                        volume: (producer * 16 + step + 1) as f32 / 65.0,
                    })
                    .unwrap();
                }
            });
        }
        barrier.wait();
        run.audio.capture_commands(Default::default()).unwrap()
    });
    run.samples.clear();
    run.render(73);
    let log = finish(run, capture);
    assert_eq!(
        log.checkpoint.as_ref().unwrap().position.order + log.commands.len() as u64,
        65
    );
}

#[test]
fn command_capture_checkpoint_preserves_idle_rendering_and_no_render_captures() {
    let mut run = Run::new();
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(17);
    run.render(19);
    assert!(run.samples.iter().all(|value| *value == 0.0));
    finish(run, capture);
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    capture.stop();
    let replay = AudioCommandReplay::new(capture.snapshot(), &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.is_finished());
    assert_eq!(replay.total_frames(), 0);
}

#[test]
fn command_capture_checkpoint_restores_scheduled_voices_and_holes_in_the_voice_table() {
    let mut run = Run::configured(AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 2,
        virtual_voices: 4,
        ..Default::default()
    });
    let first = voice(&mut run, 0.1, None);
    let second = voice(&mut run, 0.2, None);
    voice(&mut run, 0.3, None);
    voice(&mut run, 0.4, Some(211.into()));
    run.render(17);
    run.audio
        .try_send(AudioCommand::StopVoice {
            voice_id: second,
            fade: AudioFade::IMMEDIATE,
        })
        .unwrap();
    run.render(19);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(7);
    voice(&mut run, 0.13, None);
    run.audio.stop_at(first, 133.into(), AudioFade::linear(0.001)).unwrap();
    run.render(311);
    let log = finish(run, capture);
    let state = log.checkpoint.unwrap();
    assert!(state.active[1].is_none());
    assert!(state.active[2].is_some());
    assert_eq!(state.scheduled.iter().flatten().count(), 1);
}

#[test]
fn command_capture_checkpoint_preserves_spatial_filters_crossfades_and_processed_bus_effects() {
    let mut kinds = vec![AudioSpatializer::Panning];
    if cfg!(feature = "hrtf") {
        kinds.push(AudioSpatializer::Hrtf);
    }
    for kind in kinds {
        for named in [false, true] {
            let mut config = AudioMixerSettings {
                buffer_size: 64,
                physical_voices: 4,
                virtual_voices: 4,
                spatializer: kind,
                ..Default::default()
            };
            config.master.effects.push(AudioEffectConfig::Delay {
                time_ms: 0.7,
                feedback: 0.37,
                mix: 0.4,
            });
            config.buses.push(AudioBusConfig {
                name: "Room".into(),
                id: Some(9),
                effects: vec![AudioEffectConfig::Delay {
                    time_ms: 0.3,
                    feedback: 0.2,
                    mix: 1.0,
                }],
                ..Default::default()
            });
            let mut run = Run::configured(config);
            let mut buses = [None; MAX_REVERB_BUSES];
            buses[0] = Some(AudioBusId(9));
            let prepared = RecordedAudioReverbZones {
                buses,
                #[cfg(feature = "dimension-2d")]
                soft_2d: Vec::new(),
                #[cfg(feature = "dimension-2d")]
                rooms_2d: Vec::new(),
                #[cfg(feature = "dimension-3d")]
                soft_3d: Vec::new(),
                #[cfg(feature = "dimension-3d")]
                rooms_3d: vec![RecordedAudioRoomSend3D {
                    priority: 0,
                    geometry: PlacedZone3D::Sphere {
                        translation: [0.0, 0.0, 0.0],
                        radius: 10.0,
                    },
                    send: Some(RecordedAudioSendPayload {
                        bus: AudioBusId(9),
                        layers: ZoneLayerMask::ALL.value(),
                        listener_mask: 0xFF,
                        weight: 1.0,
                        blend_distance: 0.0,
                        level: 0.4,
                        fade_seconds: 0.017,
                    }),
                }],
            }
            .into_prepared()
            .unwrap();
            run.audio.publish_reverb_sends(prepared, 1).unwrap();
            run.audio
                .set_listener_zone_filter(
                    2,
                    ListenerZoneFilter {
                        dimension: AudioGeometryDimension::ThreeD,
                        layers: 0x0F,
                    },
                )
                .unwrap();
            run.audio
                .set_listener(
                    2,
                    Some(AudioListener {
                        state: ListenerState {
                            position: glam::Vec3::new(-0.2, 0.3, 0.1),
                            ..Default::default()
                        },
                        weight: 0.71,
                        ..Default::default()
                    }),
                )
                .unwrap();
            let id = run
                .audio
                .play(
                    &clip(),
                    &AudioPlayOptions {
                        looping: true,
                        spatializer: named.then(|| {
                            match kind {
                                AudioSpatializer::Panning => "panning",
                                AudioSpatializer::Hrtf => "hrtf",
                            }
                            .into()
                        }),
                        ..Default::default()
                    },
                )
                .unwrap();
            run.audio
                .try_send(AudioCommand::SetVoicePosition {
                    voice_id: id,
                    position: glam::Vec3::new(0.3, 0.7, 0.1),
                    source_rotation: None,
                })
                .unwrap();
            run.audio
                .set_voice_listeners(
                    id,
                    AudioListenerSelection {
                        mask: 255,
                        blend: AudioListenerBlend::Weighted,
                    },
                )
                .unwrap();
            run.audio
                .try_send(AudioCommand::SetVoiceListenerOcclusion {
                    voice_id: id,
                    listener: 2,
                    occlusion: Some(AudioOcclusion {
                        occlusion: 0.73,
                        obstruction: 0.29,
                    }),
                })
                .unwrap();
            run.render(179);
            run.audio
                .try_send(AudioCommand::SetVoicePosition {
                    voice_id: id,
                    position: glam::Vec3::new(-0.71, -0.21, 0.7),
                    source_rotation: None,
                })
                .unwrap();
            run.render(3);
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(17);
            run.audio
                .try_send(AudioCommand::SetVoiceListenerOcclusion {
                    voice_id: id,
                    listener: 2,
                    occlusion: None,
                })
                .unwrap();
            run.render(13);
            run.audio.set_listener(2, None).unwrap();
            run.audio
                .publish_reverb_sends(PreparedAudioReverbZones::default(), 2)
                .unwrap();
            run.render(19);
            run.audio.seek(id, 0.003).unwrap();
            run.render(217);
            finish(run, capture);
        }
    }
}

#[test]
fn command_capture_checkpoint_bounds_storage() {
    let mut run = Run::new();
    voice(&mut run, 0.7, None);
    run.render(37);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    run.render(71);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::CapacityExceeded);
    assert_eq!(log.status.checkpoint_bytes, 256);
    assert!(log.checkpoint.is_none());
    assert!(run.samples.iter().any(|value| value.abs() > 0.01));
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_checkpoint_queue_refusal_and_discard_are_explicit() {
    let (mut audio, rx, mut mixer) = setup(1);
    audio.set_master_volume(0.3).unwrap();
    assert!(matches!(
        audio.capture_commands(Default::default()),
        Err(AudioError::CommandQueueFull)
    ));
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    assert_eq!(mixer.master_volume, 0.3);
    let capture = audio.capture_commands(Default::default()).unwrap();
    assert_eq!(capture.snapshot().status.checkpoint, AudioCheckpointStatus::Pending);
    drop(rx.recv().unwrap());
    capture.stop();
    assert_eq!(capture.snapshot().status.checkpoint, AudioCheckpointStatus::Discarded);
    let next = audio.capture_commands(Default::default()).unwrap();
    begin(&rx, &mut mixer);
    next.stop();
    assert_eq!(next.snapshot().status.checkpoint, AudioCheckpointStatus::Ready);
}

#[test]
fn command_capture_checkpoint_rejects_invalid_slots_filters_formats_and_positions() {
    let mut run = Run::new();
    voice(&mut run, 0.7, None);
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    let log = finish(run, capture);
    for fault in 0..12 {
        let mut invalid = log.clone();
        let state = invalid.checkpoint.as_mut().unwrap();
        match fault {
            0 => state.limits.max_frames = usize::MAX,
            1 => state.sample_rate = 1,
            2 => state.master_id = AudioBusId(999),
            3 => state.master_volume = f32::NAN,
            4 => {
                state.active.pop();
            }
            5 => state.scheduled[0] = state.active[0].clone(),
            6 => state.active[0].as_mut().unwrap().physical_slot = Some(999),
            7 => state.spatial[0].as_mut().unwrap().listeners[0].filter.history.clear(),
            8 => state.spatial[0].as_mut().unwrap().listeners[0].path_filter.gain = f32::NAN,
            9 => state.spatial[0].as_mut().unwrap().listeners[0].direction = glam::Vec3::ZERO,
            10 => state.position.render_frame += 1,
            11 => state.position.render_block += 1,
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}
