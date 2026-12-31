use crate::*;
use acacia_audio_core::{AudioVoiceId, clip::AudioClip};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::RoomGraph2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::rooms::RoomGraph3D;
use acacia_audio_spatial::{
    geometry::AudioGeometryDimension, geometry::AudioGeometryOcclusion, geometry::AudioGeometryOcclusionState,
    geometry::AudioGeometryOcclusionStatus, schema::AudioRoom, spatial::ListenerState,
    spatial::listeners::AudioListener, spatial::listeners::AudioListenerBlend,
    spatial::listeners::AudioListenerSelection, spatial::occlusion::AudioOcclusion,
};
#[cfg(feature = "dimension-3d")]
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
#[cfg(feature = "dimension-3d")]
use glam::Quat;
use glam::Vec3;

const THIN: AudioOcclusion = AudioOcclusion {
    occlusion: 0.2,
    obstruction: 0.0,
};
const THICK: AudioOcclusion = AudioOcclusion {
    occlusion: 0.9,
    obstruction: 0.1,
};
const FRAMES: usize = 16_384;

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
}

fn options() -> AudioGeometryOcclusion {
    AudioGeometryOcclusion {
        dimension: if cfg!(feature = "physics-3d") {
            AudioGeometryDimension::ThreeD
        } else {
            AudioGeometryDimension::TwoD
        },
        query_interval_seconds: 0.0,
        surface_materials: true,
        ..Default::default()
    }
}

impl Harness {
    /// A voice between two listeners, off their axis so neither pan is exact.
    fn new(samples: Vec<f32>) -> Self {
        let config = AudioMixerSettings {
            buffer_size: 32,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(64);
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
        let clip = AudioClip::buffered(samples.into(), 48_000, 1, FRAMES as u64, 0.0);
        let voice = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    listeners: AudioListenerSelection {
                        mask: 0x81,
                        blend: AudioListenerBlend::Weighted,
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: Vec3::new(0.0, 0.0, -1.0),
                source_rotation: None,
            })
            .unwrap();
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        audio.set_geometry_occlusion(voice, Some(options())).unwrap();
        Self {
            audio,
            mixer,
            rx,
            voice,
        }
    }

    fn state(&self) -> AudioGeometryOcclusionState {
        self.audio.voice_geometry_occlusion(self.voice).unwrap().unwrap()
    }

    fn occlusion(&self, listener: usize) -> Option<AudioOcclusion> {
        self.audio.voice_listener_occlusion(self.voice, listener).unwrap()
    }

    /// Render past the filter's settling and measure the last block.
    fn level(&mut self) -> f32 {
        let mut output = [0.0; 2048];
        for _ in 0..4 {
            for command in self.rx.try_iter() {
                self.mixer.apply_command(command).unwrap();
            }
            self.mixer.render(&mut output, 1024, 2, 48_000);
            self.mixer.advance_clock(1024);
        }
        let energy: f32 = output.iter().map(|sample| sample * sample).sum();
        (energy / output.len() as f32).sqrt()
    }
}

fn dc() -> Vec<f32> {
    vec![1.0; FRAMES]
}

/// The highest frequency a clip can hold, which a low-pass cuts hardest.
fn nyquist() -> Vec<f32> {
    (0..FRAMES)
        .map(|frame| if frame % 2 == 0 { 1.0 } else { -1.0 })
        .collect()
}

fn level_through(samples: Vec<f32>, loss: AudioOcclusion) -> f32 {
    let mut h = Harness::new(samples);
    h.audio.update_geometry_transmission(0.0, |_| Some(Some(loss)));
    assert_eq!(h.occlusion(0), Some(loss));
    assert_eq!(h.occlusion(7), Some(loss));
    assert_eq!(h.state().blocked_listeners, 0x81);
    h.level()
}

#[test]
fn two_materials_differ_in_filter() {
    let thin = level_through(nyquist(), THIN) / level_through(dc(), THIN);
    let thick = level_through(nyquist(), THICK) / level_through(dc(), THICK);
    assert!(
        thick * 3.0 < thin,
        "the thick material should keep far less of the highs: {thick} against {thin}"
    );
    assert!(level_through(dc(), THICK) < level_through(dc(), THIN));
}

#[test]
fn a_material_equal_to_blocked_matches_the_binary_result() {
    let blocked = options().blocked;
    let material = level_through(nyquist(), blocked);
    let mut binary = Harness::new(nyquist());
    binary.audio.update_geometry_occlusion(0.0, |_| Some(true));
    assert_eq!(binary.level(), material);
}

#[test]
fn a_clear_ray_clears_the_path_and_an_unavailable_world_is_reported() {
    let mut h = Harness::new(dc());
    h.audio.update_geometry_transmission(0.0, |_| Some(Some(THIN)));
    h.audio.update_geometry_transmission(0.0, |_| Some(None));
    assert_eq!(h.state().status, AudioGeometryOcclusionStatus::Ready);
    assert_eq!(h.state().checked_listeners, 0x81);
    assert_eq!(h.state().blocked_listeners, 0);
    assert_eq!(h.occlusion(0), None);
    assert_eq!(h.occlusion(7), None);

    h.audio.update_geometry_transmission(0.0, |_| Some(Some(THIN)));
    h.audio.update_geometry_transmission(0.0, |_| None);
    assert_eq!(h.state().status, AudioGeometryOcclusionStatus::WorldUnavailable);
    assert_eq!(h.state().blocked_listeners, 0);
    assert_eq!(h.occlusion(0), None);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_listener_with_a_room_route_casts_no_ray() {
    let mut h = Harness::new(dc());
    // A room holding listener 0 alone: the voice and listener 7 are outdoors.
    let room = AudioRoom {
        name: "Hall".into(),
        room_tone: None,
        room_tone_volume: 1.0,
        wall_material: None,
    };
    let geometry = ZoneGeometry3D::prepare(
        &ZoneShape3D::Sphere { radius: 0.5 },
        -Vec3::X,
        Quat::IDENTITY,
        Vec3::ONE,
    )
    .unwrap();
    let graph = RoomGraph3D::new(&[(&room, 0, &geometry)], &[]);
    h.audio.update_room_paths(
        #[cfg(feature = "dimension-2d")]
        &RoomGraph2D::default(),
        &graph,
    );
    assert!(h.audio.voice_paths(h.voice).0[0].is_some());
    assert!(h.audio.voice_paths(h.voice).0[7].is_none());
    let mut asked = Vec::new();
    h.audio.update_geometry_transmission(0.0, |ray| {
        asked.push(ray.listener_index);
        Some(Some(THIN))
    });
    assert_eq!(asked, [7]);
    assert_eq!(h.state().checked_listeners, 0x81);
    assert_eq!(h.state().blocked_listeners, 0x80);
    assert_eq!(h.occlusion(0), None);
    assert_eq!(h.occlusion(7), Some(THIN));
}

#[test]
fn old_options_stay_binary() {
    assert!(!AudioGeometryOcclusion::default().surface_materials);
    let mut table = acacia_binary::Table::new();
    table.insert("query_interval_seconds".to_string(), acacia_binary::Value::Float(0.5));
    let decoded: AudioGeometryOcclusion = acacia_binary::from_value(acacia_binary::Value::Table(table)).unwrap();
    assert!(!decoded.surface_materials);
    assert_eq!(decoded.query_interval_seconds, 0.5);
}
