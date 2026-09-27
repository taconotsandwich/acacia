use super::*;
use crate::{BusCpuCost, CpuCost, VoiceSend};
use std::time::Duration;

fn voice(engine: &mut MixerEngine, id: u32, bus: u32) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([0.1; 128]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus: BusId(bus),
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
        BusConfig {
            sidechain: Some(SidechainConfig {
                key_bus: "Key".into(),
                ..Default::default()
            }),
            ..bus("Music")
        },
    ]);
    config.sends.push(SendConfig {
        source: "A".into(),
        target: "Return".into(),
        level: 1.0,
        tap: SendTap::PostFader,
    });
    let mut engine = MixerEngine::new_from_config(&config);
    voice(&mut engine, 1, 1);
    voice(&mut engine, 2, 3);
    engine
        .apply_command(AudioCommand::SetVoiceSend {
            voice_id: VoiceId(1),
            send: VoiceSend {
                bus: BusId(2),
                level: 1.0,
                tap: SendTap::PostFader,
            },
        })
        .unwrap();
    let graph = &mut engine.graph;
    let costs = [13, 2, 3, 7, 11];
    let operations = measure_memory_operations(|| {
        graph.profile.begin(&graph.layout);
        for (id, micros) in [(1, 10), (2, 5)] {
            graph.profile.voice(
                engine.active_voices.get(&VoiceId(id)).unwrap(),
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
    graph.profile.begin_if_needed(&graph.layout);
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
            .map(|index| BusConfig {
                id: Some(1000 + index),
                ..bus(&format!("Bus{index}"))
            })
            .collect(),
    );
    let mut engine = MixerEngine::new_from_config(&config);
    voice(&mut engine, 1, 1062);
    let graph = &mut engine.graph;
    graph.profile.begin(&graph.layout);
    graph.profile.voice(
        engine.active_voices.get(&VoiceId(1)).unwrap(),
        &graph.layout,
        Duration::from_micros(17),
    );
    graph.profile.bus(63, Duration::from_micros(3));
    graph.profile.publish(&graph.buses);
    assert_eq!(graph.buses[63].meter.inclusive_cost.read().avg_micros, 20);
    assert_eq!(graph.buses[0].meter.inclusive_cost.read().avg_micros, 20);
    assert_eq!(
        graph.buses[1].meter.inclusive_cost.read(),
        CpuCost::default()
    );
    graph.buses[63].meter.reset();
    assert_eq!(
        graph.buses[63].meter.inclusive_cost.read(),
        CpuCost::default()
    );
    assert_eq!(
        graph.buses[63].meter.exclusive_cost.read(),
        CpuCost::default()
    );
    assert_eq!(BusCpuCost::default().exclusive, CpuCost::default());
}
