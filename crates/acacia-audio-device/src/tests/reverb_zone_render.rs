use crate::*;
#[cfg(feature = "dimension-3d")]
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_core::engine::ToScript;

use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId, channels::AudioSpeakerLayout, clip::AudioClip};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::reverb_snapshot::RecordedAudioRoomSend2D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::reverb_snapshot::RecordedAudioSendPayload;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::reverb_snapshot::{RecordedAudioRoomSend3D, RecordedAudioSoftSend3D};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::listeners::{AudioListener, AudioListenerBlend, AudioListenerSelection};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::{AudioGeometryDimension, spatial::listeners::ListenerZoneFilter};
use acacia_audio_spatial::{MAX_REVERB_BUSES, PreparedAudioReverbZones, RecordedAudioReverbZones};
#[cfg(feature = "dimension-2d")]
use acacia_zone::PlacedZone2D;
#[cfg(feature = "dimension-3d")]
use acacia_zone::{PlacedZone3D, ZoneLayerMask};

#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use glam::Vec3;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    #[cfg_attr(not(feature = "dimension-3d"), allow(dead_code))]
    voice: AudioVoiceId,
}

impl Harness {
    fn base_config() -> AudioMixerSettings {
        AudioMixerSettings {
            mix_layout: Some(AudioSpeakerLayout::mono()),
            sample_rate: 1_000,
            buffer_size: 8,
            physical_voices: 2,
            virtual_voices: 4,
            buses: vec![
                AudioBusConfig {
                    name: "Dry".into(),
                    id: Some(41),
                    volume_db: -80.0,
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Room".into(),
                    id: Some(9),
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Hall".into(),
                    id: Some(10),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn new(capacity: usize) -> Self {
        let config = Self::base_config();
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let mut audio = AudioState::new(tx, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let clip = AudioClip::buffered(vec![1.0; 512].into(), 1_000, 1, 512, 0.512);
        let voice = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    bus: AudioBusId::from_raw(41),
                    ..Default::default()
                },
            )
            .unwrap();
        engine.apply_command(rx.recv().unwrap()).unwrap();
        audio
            .try_send(AudioCommand::SetVoicePosition {
                voice_id: voice,
                position: Vec3::ZERO,
                source_rotation: None,
            })
            .unwrap();
        engine.apply_command(rx.recv().unwrap()).unwrap();
        Self {
            audio,
            engine,
            rx,
            voice,
        }
    }

    #[cfg(feature = "dimension-3d")]
    fn zone_3d(&mut self, revision: u64, bus: u32, level: f32, fade_seconds: f32, listener_mask: u8) {
        self.audio
            .publish_reverb_sends(
                room_3d_snapshot(bus, level, fade_seconds, listener_mask, 0xFFFFFFFF),
                revision,
            )
            .unwrap();
    }

    fn render<const N: usize>(&mut self) -> [f32; N] {
        let mut output = [0.0; N];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for command in self.rx.try_iter() {
                self.engine.apply_command(command).unwrap();
            }
            self.engine.render(&mut output, N, 1, 1_000);
            self.engine.advance_clock(N as u64);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        output
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn payload(bus: u32, level: f32, fade_seconds: f32, listener_mask: u8, layers: u32) -> RecordedAudioSendPayload {
    RecordedAudioSendPayload {
        bus: AudioBusId::from_raw(bus),
        layers,
        listener_mask,
        weight: 1.0,
        blend_distance: 0.0,
        level,
        fade_seconds,
    }
}

#[cfg(feature = "dimension-3d")]
fn room_3d_snapshot(
    bus: u32,
    level: f32,
    fade_seconds: f32,
    listener_mask: u8,
    layers: u32,
) -> PreparedAudioReverbZones {
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(bus));
    RecordedAudioReverbZones {
        buses,
        rooms_3d: vec![RecordedAudioRoomSend3D {
            priority: 0,
            geometry: PlacedZone3D::Sphere {
                translation: [0.0, 0.0, 0.0],
                radius: 5.0,
            },
            send: Some(payload(bus, level, fade_seconds, listener_mask, layers)),
        }],
        ..Default::default()
    }
    .into_prepared()
    .unwrap()
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn reverb_zone_routes_preserve_manual_sends_and_fade_on_the_dsp_clock() {
    let mut h = Harness::new(16);
    h.audio
        .apply_preset(
            h.voice,
            &acacia_audio_voice::voice::preset::AudioPreset {
                sends: vec![acacia_audio_voice::voice::routing::VoiceSend {
                    bus: AudioBusId::from_raw(9),
                    level: 0.25,
                    tap: AudioSendTap::PostFader,
                }],
                ..Default::default()
            },
        )
        .unwrap();
    h.zone_3d(1, 9, 0.5, 0.004, 0xFF);
    for (actual, expected) in h
        .render::<8>()
        .into_iter()
        .zip([0.375, 0.5, 0.625, 0.75, 0.75, 0.75, 0.75, 0.75])
    {
        close(actual, expected);
    }
    h.audio.set_reverb_level(h.voice, 0.0).unwrap();
    for (actual, expected) in h
        .render::<8>()
        .into_iter()
        .zip([0.625, 0.5, 0.375, 0.25, 0.25, 0.25, 0.25, 0.25])
    {
        close(actual, expected);
    }
    assert_eq!(
        h.audio
            .send_level(h.voice, AudioBusId::from_raw(9), AudioSendTap::PostFader)
            .unwrap(),
        0.25
    );
    h.audio
        .publish_reverb_sends(PreparedAudioReverbZones::default(), 2)
        .unwrap();
    assert_eq!(h.render::<8>(), [0.25; 8]);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn reverb_zone_routes_follow_listener_selection_and_keep_returns_with_solo() {
    let mut h = Harness::new(16);
    h.zone_3d(1, 9, 0.8, 0.0, 0x80);
    h.audio
        .set_listener(
            7,
            Some(AudioListener {
                weight: 3.0,
                ..Default::default()
            }),
        )
        .unwrap();
    h.audio
        .set_voice_listeners(
            h.voice,
            AudioListenerSelection {
                mask: 0x81,
                blend: AudioListenerBlend::Weighted,
            },
        )
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.6);
    }
    h.engine
        .apply_command(AudioCommand::SetBusSolo {
            bus_id: AudioBusId::from_raw(41),
            soloed: true,
        })
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.6);
    }
    h.audio
        .set_voice_listeners(
            h.voice,
            AudioListenerSelection {
                mask: 1,
                blend: AudioListenerBlend::Nearest,
            },
        )
        .unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    h.audio
        .set_voice_listeners(
            h.voice,
            AudioListenerSelection {
                mask: 0x80,
                blend: AudioListenerBlend::Nearest,
            },
        )
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.8);
    }
    let mut listener = h.audio.listeners().get(7).copied().unwrap();
    listener.position = (Vec3::X * 20.0).to_script();
    h.audio.set_listener(7, Some(listener)).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn reverb_publish_rolls_back_on_queue_failure_and_retries_pending_revision() {
    let mut h = Harness::new(1);
    h.zone_3d(1, 9, 0.5, 0.0, 0xFF);
    assert_eq!(h.audio.committed_reverb_revision(), Some(1));
    assert_eq!(h.audio.pending_reverb_revision(), None);

    let next = room_3d_snapshot(9, 0.8, 0.0, 0xFF, ZoneLayerMask::ALL.value());
    assert!(matches!(
        h.audio.publish_reverb_sends(next, 2),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.committed_reverb_revision(), Some(1));
    assert_eq!(h.audio.pending_reverb_revision(), Some(2));
    assert!(matches!(
        h.audio.set_reverb_level(h.voice, 0.0),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.voice_reverb_level(h.voice).unwrap(), 1.0);
    assert_eq!(h.render::<8>(), [0.5; 8]);

    h.audio.retry_pending_reverb_sends().unwrap();
    assert_eq!(h.audio.committed_reverb_revision(), Some(2));
    assert_eq!(h.audio.pending_reverb_revision(), None);
    for value in h.render::<8>() {
        close(value, 0.8);
    }

    let mut bad_buses = [None; MAX_REVERB_BUSES];
    bad_buses[0] = Some(AudioBusId::from_raw(999));
    let invalid = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones {
        buses: bad_buses,
        ..Default::default()
    })
    .unwrap();
    assert!(h.audio.publish_reverb_sends(invalid, 3).is_err());
    assert_eq!(h.audio.committed_reverb_revision(), Some(2));
    assert_eq!(h.audio.pending_reverb_revision(), None);
    assert!(h.rx.is_empty());
}

#[cfg(not(feature = "dimension-3d"))]
#[test]
fn reverb_publish_rolls_back_on_queue_failure_and_retries_pending_revision() {
    let mut h = Harness::new(1);
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    let first = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        soft_2d: Vec::new(),
        #[cfg(feature = "dimension-2d")]
        rooms_2d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        soft_3d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        rooms_3d: Vec::new(),
    })
    .unwrap();
    h.audio.publish_reverb_sends(first, 1).unwrap();
    assert_eq!(h.audio.committed_reverb_revision(), Some(1));

    buses[1] = Some(AudioBusId::from_raw(10));
    let second = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        soft_2d: Vec::new(),
        #[cfg(feature = "dimension-2d")]
        rooms_2d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        soft_3d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        rooms_3d: Vec::new(),
    })
    .unwrap();
    assert!(matches!(
        h.audio.publish_reverb_sends(second, 2),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.committed_reverb_revision(), Some(1));
    assert_eq!(h.audio.pending_reverb_revision(), Some(2));
    let _ = h.render::<8>();

    h.audio.retry_pending_reverb_sends().unwrap();
    assert_eq!(h.audio.committed_reverb_revision(), Some(2));
    assert_eq!(h.audio.pending_reverb_revision(), None);
    assert_eq!(h.audio.reverb_sends().buses()[1], Some(AudioBusId::from_raw(10)));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn reverb_zone_fades_freeze_while_voice_is_paused_and_reset_with_the_runtime() {
    let mut h = Harness::new(8);
    h.zone_3d(1, 9, 1.0, 0.008, 0xFF);
    assert_eq!(h.render::<2>(), [0.125, 0.25]);
    h.audio.pause(h.voice).unwrap();
    assert_eq!(h.render::<16>(), [0.0; 16]);
    h.audio.resume(h.voice).unwrap();
    assert_eq!(h.render::<2>(), [0.375, 0.5]);
    h.engine.reset_runtime_generation();
    assert_eq!(h.render::<16>(), [0.0; 16]);
    let clip = AudioClip::buffered(vec![1.0; 128].into(), 1_000, 1, 128, 0.128);
    let voice = h
        .audio
        .play(
            &clip,
            &AudioPlayOptions {
                bus: AudioBusId::from_raw(41),
                ..Default::default()
            },
        )
        .unwrap();
    h.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: Vec3::ZERO,
            source_rotation: None,
        })
        .unwrap();
    assert_eq!(h.render::<16>(), [0.0; 16]);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn moving_across_regions_uses_max_fade_and_retains_fade_seconds_on_exit() {
    let mut h = Harness::new(16);
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    let prepared = RecordedAudioReverbZones {
        buses,
        soft_3d: vec![
            RecordedAudioSoftSend3D {
                priority: 0,
                geometry: PlacedZone3D::Sphere {
                    translation: [0.0, 0.0, 0.0],
                    radius: 2.0,
                },
                send: payload(9, 0.5, 0.002, 0xFF, u32::MAX),
            },
            RecordedAudioSoftSend3D {
                priority: 0,
                geometry: PlacedZone3D::Sphere {
                    translation: [0.5, 0.0, 0.0],
                    radius: 2.0,
                },
                send: payload(9, 1.0, 0.004, 0xFF, u32::MAX),
            },
        ],
        ..Default::default()
    }
    .into_prepared()
    .unwrap();
    h.audio.publish_reverb_sends(prepared, 1).unwrap();
    for (actual, expected) in h.render::<4>().into_iter().zip([0.1875, 0.375, 0.5625, 0.75]) {
        close(actual, expected);
    }

    let mut listener = h.audio.listeners().get(0).copied().unwrap();
    listener.position = (Vec3::X * 20.0).to_script();
    h.audio.set_listener(0, Some(listener)).unwrap();
    h.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: h.voice,
            position: Vec3::X * 20.0,
            source_rotation: None,
        })
        .unwrap();
    for (actual, expected) in h.render::<4>().into_iter().zip([0.5625, 0.375, 0.1875, 0.0]) {
        close(actual, expected);
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn listener_zone_filter_filters_dimensions_and_layers() {
    let mut h = Harness::new(16);
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    buses[1] = Some(AudioBusId::from_raw(10));
    let prepared = RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        rooms_2d: vec![RecordedAudioRoomSend2D {
            priority: 0,
            geometry: PlacedZone2D::Circle {
                translation: [0.0, 0.0],
                radius: 5.0,
            },
            send: Some(payload(9, 0.6, 0.0, 0xFF, 0b10)),
        }],
        #[cfg(feature = "dimension-3d")]
        rooms_3d: vec![RecordedAudioRoomSend3D {
            priority: 0,
            geometry: PlacedZone3D::Sphere {
                translation: [0.0, 0.0, 0.0],
                radius: 5.0,
            },
            send: Some(payload(10, 0.4, 0.0, 0xFF, 0b01)),
        }],
        ..Default::default()
    }
    .into_prepared()
    .unwrap();
    h.audio.publish_reverb_sends(prepared, 1).unwrap();

    #[cfg(feature = "dimension-3d")]
    for value in h.render::<4>() {
        close(value, 0.4);
    }

    #[cfg(feature = "dimension-2d")]
    {
        h.audio
            .set_listener_zone_filter(
                0,
                ListenerZoneFilter {
                    dimension: AudioGeometryDimension::TwoD,
                    layers: acacia_zone::ZoneLayerMask::new(0b10),
                },
            )
            .unwrap();
        for value in h.render::<4>() {
            close(value, 0.6);
        }
        h.audio
            .set_listener_zone_filter(
                0,
                ListenerZoneFilter {
                    dimension: AudioGeometryDimension::TwoD,
                    layers: acacia_zone::ZoneLayerMask::new(0b01),
                },
            )
            .unwrap();
        assert_eq!(h.render::<4>(), [0.0; 4]);
    }
    #[cfg(all(feature = "dimension-3d", not(feature = "dimension-2d")))]
    {
        h.audio
            .set_listener_zone_filter(
                0,
                ListenerZoneFilter {
                    dimension: AudioGeometryDimension::ThreeD,
                    layers: acacia_zone::ZoneLayerMask::new(0b10),
                },
            )
            .unwrap();
        assert_eq!(h.render::<4>(), [0.0; 4]);
    }
}

#[test]
fn retired_reverb_sends_defer_reclaim_to_control_thread_without_rt_dealloc() {
    let mut h = Harness::new(16);
    let mut buses = [None; MAX_REVERB_BUSES];
    buses[0] = Some(AudioBusId::from_raw(9));
    let first = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        soft_2d: Vec::new(),
        #[cfg(feature = "dimension-2d")]
        rooms_2d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        soft_3d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        rooms_3d: Vec::new(),
    })
    .unwrap();
    h.audio.publish_reverb_sends(first, 1).unwrap();
    let _ = h.render::<8>();
    assert_eq!(h.engine.drain_reclaims(), 1);

    buses[1] = Some(AudioBusId::from_raw(10));
    let second = PreparedAudioReverbZones::from_recorded(RecordedAudioReverbZones {
        buses,
        #[cfg(feature = "dimension-2d")]
        soft_2d: Vec::new(),
        #[cfg(feature = "dimension-2d")]
        rooms_2d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        soft_3d: Vec::new(),
        #[cfg(feature = "dimension-3d")]
        rooms_3d: Vec::new(),
    })
    .unwrap();
    h.audio.publish_reverb_sends(second, 2).unwrap();

    let _ = h.render::<8>();
    let drain_ops = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(h.engine.drain_reclaims(), 1);
    });
    assert!(drain_ops.deallocations >= 1);
    assert_eq!(h.engine.drain_reclaims(), 0);
}
