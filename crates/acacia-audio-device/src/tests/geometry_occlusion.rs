use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_core::{VoiceId, clip::AudioClip};
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_spatial::{
    geometry::GeometryDimension, geometry::GeometryOcclusionOptions,
    geometry::GeometryOcclusionState, geometry::GeometryOcclusionStatus, spatial::ListenerState,
    spatial::listeners::AudioListener, spatial::listeners::ListenerBlend,
    spatial::listeners::ListenerSelection, spatial::occlusion::OcclusionParams,
};
use glam::Vec3;

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: VoiceId,
}

fn options() -> GeometryOcclusionOptions {
    GeometryOcclusionOptions {
        dimension: if cfg!(feature = "physics-3d") {
            GeometryDimension::ThreeD
        } else {
            GeometryDimension::TwoD
        },
        query_interval_seconds: 0.5,
        ..Default::default()
    }
}

impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioConfig {
            buffer_size: 32,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        for (index, x) in [(0, -1.0), (7, 1.0)] {
            audio
                .set_listener(
                    index,
                    Some(AudioListener {
                        state: ListenerState {
                            position: Vec3::X * x,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                )
                .unwrap();
            mixer.apply_command(rx.recv().unwrap()).unwrap();
        }
        let clip = AudioClip::buffered(vec![1.0; 16384].into(), 48_000, 1, 16384, 0.0);
        let voice = audio
            .play(
                &clip,
                &PlayOptions {
                    listeners: ListenerSelection {
                        mask: 0x81,
                        blend: ListenerBlend::Weighted,
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: Vec3::ZERO,
                source_rotation: None,
            })
            .unwrap();
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        audio
            .set_geometry_occlusion(voice, Some(options()))
            .unwrap();
        Self {
            audio,
            mixer,
            rx,
            voice,
        }
    }
    fn state(&self) -> GeometryOcclusionState {
        self.audio
            .voice_geometry_occlusion(self.voice)
            .unwrap()
            .unwrap()
    }
    fn render(&mut self) -> [f32; 2] {
        let mut output = [0.0; 2048];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for command in self.rx.try_iter() {
                self.mixer.apply_command(command).unwrap();
            }
            self.mixer.render(&mut output, 1024, 2, 48_000);
            self.mixer.advance_clock(1024);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        [output[2046], output[2047]]
    }
}

fn close(actual: [f32; 2], expected: [f32; 2]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    }
}

#[test]
fn geometry_occlusion_queries_each_path_and_respects_the_update_interval() {
    let mut h = Harness::new(16);
    assert_eq!(h.state().status, GeometryOcclusionStatus::Pending);
    let mut rays = 0;
    h.audio.update_geometry_occlusion(0.0, |ray| {
        rays += 1;
        assert_eq!(ray.source, Vec3::ZERO);
        assert_eq!(ray.source_entity, None);
        assert_eq!(ray.options, options());
        assert_eq!(ray.listener.x < 0.0, ray.listener_index == 0);
        Some(ray.listener_index == 0)
    });
    assert_eq!(rays, 2);
    assert_eq!(
        (h.state().checked_listeners, h.state().blocked_listeners),
        (0x81, 1)
    );
    close(h.render(), [0.175, 0.5]);
    h.audio
        .update_geometry_occlusion(0.25, |_| panic!("interval has not elapsed"));
    h.audio.update_geometry_occlusion(0.25, |_| Some(false));
    assert_eq!(h.state().blocked_listeners, 0);
    close(h.render(), [0.5, 0.5]);
    h.audio
        .set_voice_listeners(
            h.voice,
            ListenerSelection {
                mask: 0x80,
                ..Default::default()
            },
        )
        .unwrap();
    h.audio.update_geometry_occlusion(0.0, |ray| {
        assert_eq!(ray.listener_index, 7);
        Some(true)
    });
    assert_eq!(
        (h.state().checked_listeners, h.state().blocked_listeners),
        (0x80, 0x80)
    );
    close(h.render(), [0.0, 0.35]);
}

#[test]
fn geometry_occlusion_retries_full_queues_without_publishing_partial_listener_results() {
    let mut h = Harness::new(1);
    h.audio
        .try_send(AudioCommand::SetVoicePan {
            voice_id: h.voice,
            pan: 0.0,
        })
        .unwrap();
    h.audio.update_geometry_occlusion(0.0, |_| Some(true));
    assert_eq!(h.state().status, GeometryOcclusionStatus::Pending);
    assert_eq!(h.audio.voice_listener_occlusion(h.voice, 0).unwrap(), None);
    assert_eq!(h.audio.voice_listener_occlusion(h.voice, 7).unwrap(), None);
    close(h.render(), [0.5, 0.5]);
    h.audio.update_geometry_occlusion(0.0, |_| Some(true));
    assert_eq!(h.state().blocked_listeners, 0x81);
    assert_eq!(h.rx.len(), 1);
    assert!(h.audio.set_geometry_occlusion(h.voice, None).is_err());
    assert_eq!(h.state().blocked_listeners, 0x81);
    close(h.render(), [0.175, 0.175]);
    h.audio.set_geometry_occlusion(h.voice, None).unwrap();
    assert_eq!(h.audio.voice_geometry_occlusion(h.voice).unwrap(), None);
    close(h.render(), [0.5, 0.5]);
}

#[test]
fn geometry_occlusion_uses_accepted_positions_and_recovers_from_missing_worlds() {
    let mut h = Harness::new(1);
    h.audio
        .try_send(AudioCommand::SetVoicePan {
            voice_id: h.voice,
            pan: 0.0,
        })
        .unwrap();
    assert!(
        h.audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: h.voice,
                position: Vec3::X * 9.0,
                source_rotation: None
            })
            .is_err()
    );
    h.audio.update_geometry_occlusion(0.0, |ray| {
        assert_eq!(ray.source, Vec3::ZERO);
        Some(true)
    });
    h.render();
    h.audio.update_geometry_occlusion(0.0, |_| Some(true));
    h.render();
    h.audio.update_geometry_occlusion(0.5, |_| None);
    assert_eq!(h.state().status, GeometryOcclusionStatus::WorldUnavailable);
    close(h.render(), [0.5, 0.5]);
    h.audio.update_geometry_occlusion(0.0, |_| Some(false));
    assert_eq!(h.state().status, GeometryOcclusionStatus::Ready);
    h.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: h.voice,
            position: Vec3::Z,
            source_rotation: None,
        })
        .unwrap();
    h.render();
    h.audio.update_geometry_occlusion(0.5, |ray| {
        assert_eq!(ray.source, Vec3::Z);
        Some(false)
    });
    h.audio
        .try_send(AudioCommand::UpdateVoice {
            voice_id: h.voice,
            source_rotation: None,
            spatial: None,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            listeners: ListenerSelection::default(),
        })
        .unwrap();
    h.render();
    h.audio
        .update_geometry_occlusion(0.0, |_| panic!("nonspatial voice cannot issue a ray"));
    assert_eq!(h.state().status, GeometryOcclusionStatus::NoPosition);
}

#[test]
fn geometry_occlusion_validation_preserves_the_existing_configuration() {
    let mut h = Harness::new(16);
    for invalid in [
        GeometryOcclusionOptions {
            query_interval_seconds: f32::NAN,
            ..options()
        },
        GeometryOcclusionOptions {
            query_interval_seconds: -1.0,
            ..options()
        },
        GeometryOcclusionOptions {
            query_interval_seconds: 61.0,
            ..options()
        },
        GeometryOcclusionOptions {
            blocked: OcclusionParams {
                occlusion: 1.1,
                obstruction: 0.0,
            },
            ..options()
        },
    ] {
        assert!(
            h.audio
                .set_geometry_occlusion(h.voice, Some(invalid))
                .is_err()
        );
        assert_eq!(h.state().options, options());
    }
    assert!(h.rx.is_empty());
    h.audio.stop(h.voice, Fade::NONE).unwrap();
    assert!(
        h.audio
            .set_geometry_occlusion(h.voice, Some(options()))
            .is_err()
    );
    assert!(h.audio.voice_geometry_occlusion(h.voice).is_err());
}
