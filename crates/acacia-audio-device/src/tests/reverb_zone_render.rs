use crate::*;
use acacia_audio_clock::SendTap;

use acacia_audio_core::{AudioError, BusId, VoiceId, channels::SpeakerLayout, clip::AudioClip};
use acacia_audio_spatial::{
    reverb_zone::ReverbZone, reverb_zone::ReverbZoneId, spatial::listeners::AudioListener,
    spatial::listeners::ListenerBlend, spatial::listeners::ListenerSelection,
};

use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, config::BusConfig, state::options::PlayOptions,
};
use glam::Vec3;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: VoiceId,
}

impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioConfig {
            mix_layout: Some(SpeakerLayout::mono()),
            sample_rate: 1_000,
            buffer_size: 8,
            physical_voices: 2,
            virtual_voices: 4,
            buses: vec![
                BusConfig {
                    name: "Dry".into(),
                    id: Some(41),
                    volume_db: -80.0,
                    ..Default::default()
                },
                BusConfig {
                    name: "Room".into(),
                    id: Some(9),
                    ..Default::default()
                },
                BusConfig {
                    name: "Hall".into(),
                    id: Some(10),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let mut audio = AudioState::new(tx, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let clip = AudioClip::buffered(vec![1.0; 512].into(), 1_000, 1, 512, 0.512);
        let voice = audio
            .play(
                &clip,
                &PlayOptions {
                    looping: true,
                    bus: BusId(41),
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

    fn zone(&mut self, bus: u32, level: f32, fade_seconds: f32) -> ReverbZoneId {
        self.audio
            .add_reverb_zone(ReverbZone {
                bus: BusId(bus),
                level,
                fade_seconds,
                ..Default::default()
            })
            .unwrap()
    }

    fn render<const N: usize>(&mut self) -> [f32; N] {
        let mut output = [0.0; N];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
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

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn reverb_zone_routes_preserve_manual_sends_and_fade_on_the_dsp_clock() {
    let mut h = Harness::new(16);
    h.audio
        .set_send(h.voice, BusId(9), 0.25, SendTap::PostFader)
        .unwrap();
    let zone = h.zone(9, 0.5, 0.004);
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
            .send_level(h.voice, BusId(9), SendTap::PostFader)
            .unwrap(),
        0.25
    );
    h.audio.remove_reverb_zone(zone).unwrap();
    assert!(h.audio.reverb_zone(zone).is_err());
    assert_eq!(h.render::<8>(), [0.25; 8]);
}

#[test]
fn reverb_zone_routes_follow_listener_selection_and_keep_returns_with_solo() {
    let mut h = Harness::new(16);
    let zone = h.zone(9, 0.8, 0.0);
    let mut definition = h.audio.reverb_zone(zone).unwrap();
    definition.listener_mask = 0x80;
    h.audio.set_reverb_zone(zone, definition).unwrap();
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
            ListenerSelection {
                mask: 0x81,
                blend: ListenerBlend::Weighted,
            },
        )
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.6);
    }
    h.engine
        .apply_command(AudioCommand::SetBusSolo {
            bus_id: BusId(41),
            soloed: true,
        })
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.6);
    }
    h.audio
        .set_voice_listeners(
            h.voice,
            ListenerSelection {
                mask: 1,
                blend: ListenerBlend::Nearest,
            },
        )
        .unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    h.audio
        .set_voice_listeners(
            h.voice,
            ListenerSelection {
                mask: 0x80,
                blend: ListenerBlend::Nearest,
            },
        )
        .unwrap();
    for value in h.render::<8>() {
        close(value, 0.8);
    }
    let mut listener = h.audio.listeners().get(7).copied().unwrap();
    listener.state.position = Vec3::X * 20.0;
    h.audio.set_listener(7, Some(listener)).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
}

#[test]
fn reverb_zone_edits_roll_back_on_queue_failure_and_handles_do_not_alias() {
    let mut h = Harness::new(1);
    let zone = h.zone(9, 0.5, 0.0);
    assert!(matches!(
        h.audio.remove_reverb_zone(zone),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.reverb_zones().len(), 1);
    let previous = h.audio.reverb_zone(zone).unwrap();
    assert!(matches!(
        h.audio.set_reverb_zone(
            zone,
            ReverbZone {
                level: 0.8,
                ..previous
            }
        ),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.reverb_zone(zone).unwrap(), previous);
    assert!(matches!(
        h.audio.set_reverb_level(h.voice, 0.0),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.voice_reverb_level(h.voice).unwrap(), 1.0);
    assert_eq!(h.render::<8>(), [0.5; 8]);
    h.audio.remove_reverb_zone(zone).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    let replacement = h.zone(9, 0.25, 0.0);
    assert_ne!(zone, replacement);
    assert!(h.audio.set_reverb_zone(zone, previous).is_err());
    assert_eq!(h.render::<8>(), [0.25; 8]);
    assert!(
        h.audio
            .add_reverb_zone(ReverbZone {
                bus: BusId(999),
                ..previous
            })
            .is_err()
    );
    assert!(h.rx.is_empty());
}

#[test]
fn reverb_zone_fades_freeze_while_voice_is_paused_and_reset_with_the_runtime() {
    let mut h = Harness::new(8);
    h.zone(9, 1.0, 0.008);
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
            &PlayOptions {
                bus: BusId(41),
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
