use crate::*;
use acacia_audio_bank::AudioBankAssetKind;
use acacia_audio_core::{AudioError, clip::AudioClip};
use acacia_audio_mixer::event::snapshot::SnapshotData;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_source_graph::{GraphPin, SourceGraphOptions};
use acacia_audio_voice::voice::granular::GranularOptions;
use acacia_core::{Asset, AssetId};
use acacia_loader::Handle;
use std::sync::Arc;

fn clip(frames: usize) -> AudioClip {
    AudioClip::buffered(
        vec![0.25; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    )
}

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(value));
    handle
}

#[test]
fn banks_unload_preserves_queued_and_playing_samples_and_render_is_allocation_free() {
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 2,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let banks = audio.banks().clone();
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 1024)
        .unwrap();
    let id = banks.create("playing").unwrap();
    banks
        .insert(
            id,
            "tone",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(clip(256).clone()),
            ),
        )
        .unwrap();
    let handle = banks.asset::<AudioClip>(id, "tone").unwrap();
    let source = handle.get().unwrap();
    audio.play(&*source, &PlayOptions::default()).unwrap();
    drop(source);
    drop(handle);
    banks.unload(id).unwrap();
    assert_eq!(banks.memory().samples().resident_bytes(), 1024);
    let mut output = [0.0; 64];
    let command = rx.recv().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
        engine.render(&mut output, 32, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().any(|sample| *sample > 0.0));
    assert!(matches!(
        audio.play(&clip(1), &PlayOptions::default()),
        Err(AudioError::MemoryBudget { .. })
    ));
    drop(audio);
    assert_eq!(banks.memory().samples().resident_bytes(), 1024);
    drop(engine);
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
}

#[test]
fn banks_sample_budget_covers_granular_and_graph_playback_before_voice_admission() {
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let source = Arc::new(clip(128));
    audio
        .banks()
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 511)
        .unwrap();
    assert!(matches!(
        audio.play_granular(&source, GranularOptions::default(), &PlayOptions::default()),
        Err(AudioError::MemoryBudget { .. })
    ));
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            SourceGraphOptions::default(),
            |_| Some(source.clone()),
        )
        .unwrap();
    assert!(matches!(
        audio.play(&graph, &PlayOptions::default()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(audio.banks().memory().samples().resident_bytes(), 0);
    audio
        .banks()
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 512)
        .unwrap();
    audio.play(&graph, &PlayOptions::default()).unwrap();
    assert_eq!(audio.banks().memory().samples().pcm_bytes, 512);
    assert!(matches!(
        rx.recv().unwrap(),
        AudioCommand::PlaySourceGraph { .. }
    ));
}

#[test]
fn graph_and_snapshot_assets_share_a_bank_and_graph_keeps_its_resolved_samples() {
    let config = AudioConfig::default();
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let banks = audio.banks().clone();
    let bank = banks.create("group").unwrap();
    let source = loaded(clip(16));
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: source.id().to_string(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let graph = loaded(definition);
    let snapshot = loaded(SnapshotData {
        name: "snapshot".into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), -6.0)],
        effect_params: vec![],
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    });
    banks
        .insert(bank, "tone", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    banks
        .insert(bank, "graph", AudioBankAsset::try_from(&graph).unwrap())
        .unwrap();
    banks
        .insert(
            bank,
            "snapshot",
            AudioBankAsset::try_from(&snapshot).unwrap(),
        )
        .unwrap();
    assert_eq!(banks.info(bank).unwrap().asset_count, 3);
    assert_eq!(
        banks.asset_kind(bank, "snapshot").unwrap(),
        AudioBankAssetKind::Snapshot
    );
    assert_eq!(
        banks
            .asset::<SourceGraphDefinition>(bank, "graph")
            .unwrap()
            .id(),
        graph.id()
    );
    let retained = banks.asset::<SnapshotData>(bank, "snapshot").unwrap();
    assert!(Arc::ptr_eq(
        &retained.get().unwrap(),
        &snapshot.get().unwrap()
    ));
    let exported_graph = banks.asset::<SourceGraphDefinition>(bank, "graph").unwrap();
    assert!(Arc::ptr_eq(
        &exported_graph.get().unwrap(),
        &graph.get().unwrap()
    ));
    drop(exported_graph);
    let graph = banks
        .asset::<SourceGraphDefinition>(bank, "graph")
        .unwrap()
        .get()
        .unwrap()
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            SourceGraphOptions::default(),
            |reference| banks.resolve::<AudioClip>(reference)?.ok()?.get(),
        )
        .unwrap();
    drop(source);
    drop(snapshot);
    banks.unload(bank).unwrap();
    assert_eq!(retained.get().unwrap().name, "snapshot");
    audio.play(&graph, &PlayOptions::default()).unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    while let Ok(command) = rx.try_recv() {
        engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 16];
    engine.render(&mut output, 8, 2, 48_000);
    assert!(output.iter().any(|sample| *sample > 0.0));
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
}
