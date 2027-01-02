use crate::config::{AudioBusConfig, AudioMixerSettings, AudioSendConfig};
use crate::mixer::MixerEngine;
use crate::mixer::topology::{MAX_CONFIG_SENDS, MAX_DYNAMIC_SENDS};
use crate::{AudioCommand, config::BusSend};
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioBusId, AudioMemory};
use acacia_audio_voice::voice::modulation::MAX_MODULATORS;
use acacia_audio_voice::voice::routing::{MAX_VOICE_SENDS, VoiceSend};

/// Buses B0 to B20 under Master, each sending to every bus before it until
/// 193 sends exist: B20 sends to B0, B1 and B2.
fn crowded() -> AudioMixerSettings {
    let pairs = (0..21_u32).flat_map(|source| (0..source).map(move |target| (source, target)));
    AudioMixerSettings {
        buses: (0..21)
            .map(|index| AudioBusConfig {
                name: format!("B{index}"),
                id: Some(100 + index),
                ..Default::default()
            })
            .collect(),
        sends: pairs
            .take(193)
            .map(|(source, target)| AudioSendConfig {
                source: format!("B{source}"),
                target: format!("B{target}"),
                level: 0.5,
                tap: AudioSendTap::PostFader,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn a_bus_preset_replaces_sends_in_a_graph_past_its_dynamic_headroom() {
    let mut engine = MixerEngine::new_from_config(&crowded());
    let slots = engine.graph.layout.sends.len();
    assert!(slots > MAX_CONFIG_SENDS - MAX_DYNAMIC_SENDS, "{slots}");
    let mut sends = [None; MAX_VOICE_SENDS];
    sends[0] = Some(VoiceSend {
        bus: AudioBusId::from_raw(100),
        level: 0.25,
        tap: AudioSendTap::PostFader,
    });
    engine
        .apply_command(AudioCommand::SetBusPreset {
            bus: AudioBusId::from_raw(120),
            effects: Default::default(),
            sends,
            modulators: [None; MAX_MODULATORS],
            retired_sends: DspBuffer::filled(slots, Default::default(), &AudioMemory::default()).unwrap(),
        })
        .unwrap();
    let layout = &engine.graph.layout;
    let index = |id| layout.index(AudioBusId::from_raw(id)).unwrap() as u16;
    let from_b20: Vec<BusSend> = layout
        .sends
        .iter()
        .flatten()
        .filter(|send| send.source == index(120))
        .copied()
        .collect();
    assert_eq!(
        from_b20,
        [BusSend {
            source: index(120),
            target: index(100),
            level: 0.25,
            tap: AudioSendTap::PostFader,
        }]
    );
    assert_eq!(layout.sends.iter().flatten().count(), 191);
}
