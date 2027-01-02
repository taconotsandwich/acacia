use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioSendConfig;
use acacia_audio_mixer::config::AudioSidechainConfig;
use acacia_audio_mixer::mixer::BusCpuCost;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::source::VoiceSource;
use std::time::Duration;

fn voice(engine: &mut MixerEngine, id: u32, bus: u32) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([0.1; 128]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus: AudioBusId::from_raw(bus),
                ..Default::default()
            },
        })
        .unwrap();
}

#[test]
fn inclusive_cost_counts_shared_audio_and_sidechain_dependencies_once_without_allocating() {
    let mut config = config(vec![
        bus("A"),
        bus("Return"),
        bus("Key"),
        AudioBusConfig {
            sidechain: Some(AudioSidechainConfig {
                key_bus: "Key".into(),
                ..Default::default()
            }),
            ..bus("Music")
        },
    ]);
    config.sends.push(AudioSendConfig {
        source: "A".into(),
        target: "Return".into(),
        level: 1.0,
        tap: AudioSendTap::PostFader,
    });
    let mut engine = MixerEngine::new_from_config(&config);
    voice(&mut engine, 1, 1);
    voice(&mut engine, 2, 3);
    engine
        .apply_command(AudioCommand::SetVoiceSend {
            voice_id: AudioVoiceId::from_raw(1),
            send: VoiceSend {
                bus: AudioBusId::from_raw(2),
                level: 1.0,
                tap: AudioSendTap::PostFader,
            },
        })
        .unwrap();
    let graph = &mut engine.graph;
    let costs = [13, 2, 3, 7, 11];
    let operations = measure_memory_operations(|| {
        graph.profile.begin(&graph.layout, &graph.buses);
        for (id, micros) in [(1, 10), (2, 5)] {
            graph.profile.voice(
                engine.active_voices.get(&AudioVoiceId::from_raw(id)).unwrap(),
                &graph.layout,
                Duration::from_micros(micros),
            );
        }
        for (index, micros) in costs.into_iter().enumerate() {
            graph.profile.bus(index, Duration::from_micros(micros));
        }
        graph.profile.publish(&graph.buses);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for (index, inclusive) in [51, 12, 15, 12, 23].into_iter().enumerate() {
        let meter = &graph.buses[index].meter;
        assert_eq!(meter.exclusive_cost.read().avg_micros, costs[index]);
        assert_eq!(meter.inclusive_cost.read().avg_micros, inclusive);
        assert_eq!(meter.inclusive_cost.read().max_micros, inclusive);
    }

    // Starting another block discards the previous block's voice contributions.
    graph.profile.begin_if_needed(&graph.layout, &graph.buses);
    for index in 0..graph.buses.len() {
        graph.profile.bus(index, Duration::ZERO);
    }
    graph.profile.publish(&graph.buses);
    assert_eq!(graph.buses[0].meter.inclusive_cost.read().avg_micros, 48);
    assert_eq!(graph.buses[0].meter.inclusive_cost.read().max_micros, 51);
}

#[test]
fn sparse_bus_ids_and_the_last_bus_use_layout_indices_for_costs() {
    let config = config(
        (0..63)
            .map(|index| AudioBusConfig {
                id: Some(1000 + index),
                ..bus(&format!("Bus{index}"))
            })
            .collect(),
    );
    let mut engine = MixerEngine::new_from_config(&config);
    voice(&mut engine, 1, 1062);
    let graph = &mut engine.graph;
    graph.profile.begin(&graph.layout, &graph.buses);
    graph.profile.voice(
        engine.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap(),
        &graph.layout,
        Duration::from_micros(17),
    );
    graph.profile.bus(63, Duration::from_micros(3));
    graph.profile.publish(&graph.buses);
    assert_eq!(graph.buses[63].meter.inclusive_cost.read().avg_micros, 20);
    assert_eq!(graph.buses[0].meter.inclusive_cost.read().avg_micros, 20);
    assert_eq!(
        graph.buses[1].meter.inclusive_cost.read(),
        CpuCost {
            measurements: 1,
            ..CpuCost::default()
        }
    );
    graph.buses[63].meter.reset();
    assert_eq!(
        graph.buses[63].meter.inclusive_cost.read(),
        CpuCost {
            window: 1,
            ..CpuCost::default()
        }
    );
    assert_eq!(
        graph.buses[63].meter.exclusive_cost.read(),
        CpuCost {
            window: 1,
            ..CpuCost::default()
        }
    );
    assert_eq!(BusCpuCost::default().exclusive, CpuCost::default());
}

#[test]
fn resetting_bus_cost_while_a_block_is_in_flight_discards_that_whole_block() {
    let mut engine = MixerEngine::new_from_config(&config(vec![bus("Music")]));
    let graph = &mut engine.graph;
    graph.profile.begin(&graph.layout, &graph.buses);
    graph.profile.bus(1, Duration::from_micros(100));
    graph.buses[1].meter.exclusive_cost.reset();
    graph.buses[1].meter.inclusive_cost.reset();
    graph.profile.publish(&graph.buses);
    let meter = &graph.buses[1].meter;
    assert_eq!(
        meter.exclusive_cost.read(),
        CpuCost {
            window: 1,
            ..Default::default()
        }
    );
    assert_eq!(
        meter.inclusive_cost.read(),
        CpuCost {
            window: 1,
            ..Default::default()
        }
    );
    graph.profile.begin(&graph.layout, &graph.buses);
    graph.profile.bus(1, Duration::from_micros(40));
    graph.profile.publish(&graph.buses);
    let value = graph.buses[1].meter.inclusive_cost.read();
    assert_eq!(
        (value.window, value.measurements, value.avg_micros, value.max_micros),
        (1, 1, 40, 40)
    );
}
