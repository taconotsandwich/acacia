use super::*;
use crate::config::{AudioBusConfig, AudioMixerSettings, AudioVcaConfig};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 8,
        buses: vec![AudioBusConfig {
            name: "Music".into(),
            ..Default::default()
        }],
        vcas: vec![AudioVcaConfig {
            name: "All".into(),
            volume_db: 0.0,
        }],
        ..Default::default()
    }
}

#[test]
fn graph_scratch_refuses_unadmitted_or_unrepresentable_buffers_without_allocating() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            GraphScratch::new(RenderLimits::new(8, 2), &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    for frames in [usize::MAX, isize::MAX as usize / 4] {
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                GraphScratch::new(RenderLimits::new(frames, 64), &memory),
                Err(AudioError::InvalidParameter { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn partial_graph_construction_releases_previously_admitted_buffers() {
    let memory = AudioMemory::default();
    let config = config();
    let limits = RenderLimits::new(8, 2);
    let graph = BusGraph::from_config(&config, &limits, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    drop(graph);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    // Refuse the final allocation after admitting the earlier graph owners.
    memory.set_limit(None, retained - 1).unwrap();
    assert!(matches!(
        BusGraph::from_config(&config, &limits, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_retirement_releases_indexes_but_keeps_shared_meter_storage() {
    let memory = AudioMemory::default();
    let config = config();
    let limits = RenderLimits::new(8, 2);
    let mut graph = BusGraph::from_config(&config, &limits, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let index_bytes = graph.buses.len() * size_of::<crate::mixer::bus::Bus>()
        + graph.vcas.len() * size_of::<super::super::Vca>()
        + graph.send_automation.len() * size_of::<acacia_audio_clock::AutomationCurve>();
    assert!(retained > index_bytes as u64);
    let observer = std::sync::Arc::clone(&graph.buses[0].meter);
    let meter_bytes = acacia_audio_core::memory::arc_storage_bytes::<crate::mixer::graph::meter::BusMeter>() as u64;
    graph.buses[1].mix_buffer.fill(0.25);
    graph.process(8, 2, config.sample_rate, 0, None);
    assert_eq!(observer.read().rms_level(), 0.25);
    drop(graph);
    assert_eq!(memory.usage(None).reserved_bytes, meter_bytes);
    assert_eq!(observer.read().rms_level(), 0.25);
    drop(observer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_preparation_reuses_unchanged_storage_and_stages_replacement_overlap() {
    let config = config();
    let memory = AudioMemory::default();
    let limits = RenderLimits::new(8, 2);
    let mut graph = BusGraph::from_config(&config, &limits, &memory).unwrap();
    graph.buses[1].mix_buffer.fill(0.5);
    graph.process(8, 2, config.sample_rate, 0, None);
    let samples = graph.buses[0].mix_buffer.to_vec();
    let history = graph.buses[0].sidechain_levels.snapshot().levels.to_vec();
    let bus_pointer = graph.buses[0].mix_buffer.as_ptr();
    let vca_pointer = graph.vcas[0].gains.as_ptr();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        let prepared = graph.prepare_buffers(limits, config.sample_rate).unwrap();
        assert!(prepared.is_none());
        graph.install_buffers(prepared);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(graph.buses[0].mix_buffer.as_ptr(), bus_pointer);
    assert_eq!(graph.vcas[0].gains.as_ptr(), vca_pointer);
    assert_eq!(&*graph.buses[0].mix_buffer, samples.as_slice());
    assert_eq!(graph.buses[0].sidechain_levels.snapshot().levels, history);

    memory.set_limit(None, u64::MAX).unwrap();
    let larger = RenderLimits::new(128, 4);
    let prepared = graph.prepare_buffers(larger, 24_000).unwrap();
    let overlap = memory.usage(None).reserved_bytes;
    assert!(overlap > retained);
    assert_eq!(graph.limits, limits);
    assert_eq!(graph.buses[0].mix_buffer.as_ptr(), bus_pointer);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, retained);

    // Refuse after all buses are prepared, while admitting the last VCA buffer.
    memory.set_limit(None, overlap - 1).unwrap();
    assert!(matches!(
        graph.prepare_buffers(larger, 24_000),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(graph.limits, limits);
    assert_eq!(graph.sample_rate, config.sample_rate);
    assert_eq!(&*graph.buses[0].mix_buffer, samples.as_slice());
    assert_eq!(graph.buses[0].sidechain_levels.snapshot().levels, history);

    memory.set_limit(None, overlap).unwrap();
    let prepared = graph.prepare_buffers(larger, 24_000).unwrap();
    graph.install_buffers(prepared);
    let replacement = memory.usage(None).reserved_bytes;
    assert!(replacement > retained && replacement < overlap);
    assert_eq!(graph.limits, larger);
    assert_eq!(graph.sample_rate, 24_000);
    assert_eq!(graph.buses[0].mix_buffer.len(), 512);
    assert_eq!(graph.buses[0].sidechain_levels.snapshot().range, 0..0);
    let reference_memory = AudioMemory::default();
    let reference = BusGraph::from_config(&config, &larger, &reference_memory).unwrap();
    assert_eq!(replacement, reference_memory.usage(None).reserved_bytes);
    assert_eq!(memory.usage(None).peak_bytes, overlap);
    drop(reference);
    drop(graph);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_sidechain_history_is_admitted_and_retains_its_memory_owner() {
    use crate::mixer::sidechain::SidechainHistory;
    use acacia_audio_capture_api::RecordedSidechainHistory;
    let memory = AudioMemory::default();
    let recorded = RecordedSidechainHistory {
        levels: vec![0.25; 16],
        pcm: vec![0.25; 32],
        channels: 2,
        delay_frames: 8,
        range: 8..24,
    };
    memory.set_limit(None, 191).unwrap();
    assert!(matches!(
        SidechainHistory::from_recorded(recorded.clone(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, 192).unwrap();
    let restored = SidechainHistory::from_recorded(recorded, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 192);
    assert_eq!(restored.delayed(16), 0.25);
    assert_eq!(restored.delayed(8), 0.0);
    let observer = memory.clone();
    drop(memory);
    assert_eq!(observer.usage(None).reserved_bytes, 192);
    drop(restored);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}
