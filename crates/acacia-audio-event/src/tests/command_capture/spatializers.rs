use super::*;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedSpatializers;
use acacia_audio_mixer::command_capture::spatializers::BorrowedSpatializers;
use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::hrtf::{self, Spatializer};
use acacia_audio_spatial::{
    SpatialParams, spatial::hrtf::PanningSpatializer, spatial::listeners::AudioListener,
    spatial::listeners::ListenerBlend, spatial::listeners::ListenerSelection,
    spatial::listeners::MAX_LISTENERS, spatial::renderers::PreparedSpatializers,
};

use acacia_audio_mixer::state::options::PlayOptions;

fn kinds() -> &'static [Spatializer] {
    #[cfg(feature = "hrtf")]
    {
        &[Spatializer::Panning, Spatializer::Hrtf]
    }
    #[cfg(not(feature = "hrtf"))]
    {
        &[Spatializer::Panning]
    }
}

fn prepared(kind: Spatializer) -> Box<PreparedSpatializers> {
    let memory = acacia_audio_core::AudioMemory::default();
    let mut prepared =
        PreparedSpatializers::new(|| hrtf::build(kind, 48000, &memory), &memory).unwrap();
    prepared.set_builtin(Some(kind), 48000);
    prepared
}

fn record(prepared: &PreparedSpatializers) -> RecordedSpatializers {
    let mut bytes = vec![0; 256 * 1024];
    let mut length = 0;
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let borrowed = BorrowedSpatializers::capture(prepared).unwrap();
        length = postcard::to_slice(&borrowed, &mut bytes).unwrap().len();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    postcard::from_bytes(&bytes[..length]).unwrap()
}

#[test]
fn command_capture_spatializers_preserve_each_listener_history_without_allocating() {
    for &kind in kinds() {
        let mut original = prepared(kind);
        for listener in 0..MAX_LISTENERS {
            let renderer = original.renderer_mut(listener);
            renderer.set_direction(listener as f32 * 0.37 - 1.1, 0.21);
            for frame in 0..listener * 17 + 3 {
                renderer.process([(frame as f32 * 0.13).sin(), 0.19]);
            }
            renderer.set_direction(1.79 - listener as f32 * 0.11, -0.39);
            renderer.process([0.7, -0.2]);
        }
        let recorded = record(&original);
        let json = serde_json::to_vec(&recorded).unwrap();
        let recorded: RecordedSpatializers = serde_json::from_slice(&json).unwrap();
        let mut restored = recorded
            .prepare(&acacia_audio_core::AudioMemory::default())
            .unwrap();
        for frame in 0..313 {
            for listener in 0..MAX_LISTENERS {
                let a = original.renderer_mut(listener);
                let b = restored.renderer_mut(listener);
                if frame == 17 {
                    a.set_direction(listener as f32 * 0.13, -0.1);
                    b.set_direction(listener as f32 * 0.13, -0.1);
                }
                let input = [(frame as f32 * 0.071).sin(), -0.31];
                assert_eq!(
                    a.process(input),
                    b.process(input),
                    "{kind:?}, listener {listener}, frame {frame}"
                );
            }
        }
    }
}

#[test]
fn command_capture_replays_named_spatializers_with_weighted_and_changing_listeners() {
    for &kind in kinds() {
        let name = match kind {
            Spatializer::Panning => "panning",
            Spatializer::Hrtf => "hrtf",
        };
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        for index in 0..MAX_LISTENERS {
            run.audio
                .set_listener(
                    index,
                    Some(AudioListener {
                        state: ListenerState {
                            position: glam::Vec3::new(index as f32 * 0.17, 0.3, 0.1),
                            ..Default::default()
                        },
                        weight: (index + 1) as f32,
                        ..Default::default()
                    }),
                )
                .unwrap();
        }
        let voice = run
            .audio
            .play(
                &clip(),
                &PlayOptions {
                    spatializer: Some(name.into()),
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        run.audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: glam::Vec3::new(0.3, 0.1, 1.1),
                source_rotation: None,
            })
            .unwrap();
        run.audio
            .set_voice_listeners(
                voice,
                ListenerSelection {
                    mask: 255,
                    blend: ListenerBlend::Weighted,
                },
            )
            .unwrap();
        run.render(97);
        run.audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: glam::Vec3::new(-0.7, 0.4, 0.1),
                source_rotation: None,
            })
            .unwrap();
        run.render(7);
        run.audio.set_listener(2, None).unwrap();
        run.audio
            .set_voice_listeners(
                voice,
                ListenerSelection {
                    mask: 0b10100101,
                    blend: ListenerBlend::Weighted,
                },
            )
            .unwrap();
        run.render(19);
        run.audio
            .set_voice_listeners(
                voice,
                ListenerSelection {
                    mask: 255,
                    blend: ListenerBlend::Nearest,
                },
            )
            .unwrap();
        run.render(113);
        streams::finish(run, capture);
    }
}

#[test]
fn command_capture_spatializers_reject_invalid_preparation_and_processing_state() {
    for &kind in kinds() {
        let recorded = record(&prepared(kind));
        for fault in 0..5 {
            let mut invalid = recorded.clone();
            match fault {
                0 => invalid.sample_rate = 0,
                1 => invalid.sample_rate = u32::MAX,
                2 => invalid.renderers[7].clear(),
                3 => invalid.renderers[3].push(0),
                4 => {
                    invalid.kind = match kind {
                        Spatializer::Panning => Spatializer::Hrtf,
                        Spatializer::Hrtf => Spatializer::Panning,
                    }
                }
                _ => unreachable!(),
            }
            assert!(
                invalid
                    .prepare(&acacia_audio_core::AudioMemory::default())
                    .is_err(),
                "{kind:?}, fault {fault}"
            );
        }
    }
    let custom = PreparedSpatializers::new(
        || Ok(Box::new(PanningSpatializer::default())),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(BorrowedSpatializers::capture(&custom).is_none());
}

#[test]
fn command_capture_spatializer_payload_limit_does_not_suppress_live_playback() {
    for &kind in kinds() {
        let mut run = Run::new();
        let capture = run
            .audio
            .capture_commands(AudioCommandCaptureOptions {
                max_payload_bytes: 256,
                ..Default::default()
            })
            .unwrap();
        run.audio
            .try_send(AudioCommand::PlayVoice {
                voice_id: VoiceId(77),
                source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
                clip_data: vec![0.3; 200].into(),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start: VoiceStart {
                    spatializer: Some(prepared(kind)),
                    spatial: Some(SpatialParams {
                        position: glam::Vec3::Z,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            })
            .unwrap();
        run.render(71);
        capture.stop();
        let log = capture.snapshot();
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
        assert_eq!(log.status.missed_commands, 1);
        assert!(log.status.payload_bytes <= 256);
        assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
    }
}
