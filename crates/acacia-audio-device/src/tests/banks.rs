use crate::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemoryCategory, clip::AudioClip, clip::AudioCodec};

use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, source_graph::GraphPin,
    source_graph::SourceGraphOptions, state::options::PlayOptions,
};
use acacia_audio_voice::voice::granular::GranularOptions;
use std::sync::Arc;

#[path = "banks/assets.rs"]
mod assets;
#[path = "banks/residency.rs"]
mod residency;

fn clip(frames: usize) -> AudioClip {
    AudioClip::buffered(
        vec![0.25; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    )
}

#[test]
fn banks_count_shared_allocations_until_the_last_owner_is_released() {
    let banks = AudioBanks::default();
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 64)
        .unwrap();
    let first = banks.create("first").unwrap();
    let second = banks.create("second").unwrap();
    let source = clip(16);
    banks
        .insert(
            first,
            "tone",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(source.clone()),
            ),
        )
        .unwrap();
    banks
        .insert(
            second,
            "same allocation",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(source.clone()),
            ),
        )
        .unwrap();
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    let handle = banks.asset::<AudioClip>(first, "tone").unwrap();
    let external = handle.get().unwrap();
    drop(source);
    banks.unload(first).unwrap();
    banks.unload(second).unwrap();
    drop(handle);
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    assert!(
        banks
            .memory()
            .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 63)
            .is_err()
    );
    assert_eq!(banks.memory().samples().limit_bytes, 64);
    drop(external);
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
    assert_eq!(banks.memory().samples().peak_bytes, 64);
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 0)
        .unwrap();
}

#[test]
fn banks_reject_over_budget_inserts_without_partial_residency() {
    let banks = AudioBanks::default();
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 32)
        .unwrap();
    let id = banks.create("budget").unwrap();
    let a = clip(4);
    let b = clip(5);
    assert!(matches!(
        banks.admit([&a, &b]),
        Err(AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Samples),
            requested: 36,
            available: 32
        })
    ));
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
    banks
        .insert(
            id,
            "a",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(a.clone()),
            ),
        )
        .unwrap();
    assert!(
        banks
            .insert(
                id,
                "b",
                crate::AudioBankAsset::Clip(
                    acacia_core::AssetId::new(),
                    std::sync::Arc::new(b.clone())
                )
            )
            .is_err()
    );
    assert_eq!(banks.asset_names(id).unwrap(), ["a"]);
    assert_eq!(banks.memory().samples().resident_bytes(), 16);
    assert_eq!(banks.memory().samples().rejected_allocations, 2);
    assert!(
        banks
            .insert(
                id,
                "a",
                crate::AudioBankAsset::Clip(
                    acacia_core::AssetId::new(),
                    std::sync::Arc::new(b.clone())
                )
            )
            .is_err()
    );
    assert_eq!(banks.memory().samples().rejected_allocations, 2);
}

#[test]
fn banks_snapshot_handles_cannot_reload_or_clear_the_resident_entry() {
    let banks = AudioBanks::default();
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 16)
        .unwrap();
    let id = banks.create("snapshots").unwrap();
    banks
        .insert(
            id,
            "tone",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(clip(4).clone()),
            ),
        )
        .unwrap();
    let snapshot = banks.asset::<AudioClip>(id, "tone").unwrap();
    assert!(snapshot.reload_with(clip(1024)));
    assert_eq!(
        banks
            .asset::<AudioClip>(id, "tone")
            .unwrap()
            .get()
            .unwrap()
            .sample_bytes(),
        16
    );
    assert_eq!(banks.memory().samples().resident_bytes(), 16);
    snapshot.set_missing();
    assert!(
        banks
            .asset::<AudioClip>(id, "tone")
            .unwrap()
            .get()
            .is_some()
    );
    assert_eq!(banks.info(id).unwrap().asset_count, 1);
}

#[test]
fn banks_trim_unpinned_banks_in_access_order_and_report_external_retention() {
    let banks = AudioBanks::default();
    let a = banks.create("a").unwrap();
    let b = banks.create("b").unwrap();
    let pinned = banks.create("pinned").unwrap();
    for id in [a, b, pinned] {
        banks
            .insert(
                id,
                "tone",
                crate::AudioBankAsset::Clip(
                    acacia_core::AssetId::new(),
                    std::sync::Arc::new(clip(16).clone()),
                ),
            )
            .unwrap();
    }
    banks.set_pinned(a, false).unwrap();
    banks.set_pinned(b, false).unwrap();
    let retained = banks.asset::<AudioClip>(a, "tone").unwrap();
    assert_eq!(banks.trim(128).resident_bytes(), 128);
    assert!(banks.info(b).is_err());
    assert!(banks.info(a).is_ok());
    assert_eq!(banks.trim(0).resident_bytes(), 128);
    assert!(banks.info(a).is_err());
    assert!(banks.info(pinned).is_ok());
    drop(retained);
    assert_eq!(banks.memory().samples().resident_bytes(), 64);
    banks.unload(pinned).unwrap();
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
}

#[test]
fn banks_keep_encoded_payloads_distinct_from_pcm_and_reject_stale_handles() {
    let banks = AudioBanks::default();
    let id = banks.create("stream").unwrap();
    let bytes: Arc<[u8]> = vec![0; 128].into();
    let source = AudioClip::streaming_encoded(
        "stream.wav".into(),
        AudioCodec::Wav,
        bytes.clone(),
        48_000,
        1,
        100,
        100.0 / 48_000.0,
    );
    banks
        .insert(
            id,
            "encoded",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(source.clone()),
            ),
        )
        .unwrap();
    assert_eq!(banks.memory().samples().encoded_bytes, 128);
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
    banks.unload(id).unwrap();
    let replacement = banks.create("stream").unwrap();
    assert_ne!(id, replacement);
    assert!(
        banks
            .insert(
                id,
                "old",
                crate::AudioBankAsset::Clip(
                    acacia_core::AssetId::new(),
                    std::sync::Arc::new(source.clone())
                )
            )
            .is_err()
    );
    drop(source);
    assert_eq!(banks.memory().samples().encoded_bytes, 128);
    drop(bytes);
    assert_eq!(banks.memory().samples().encoded_bytes, 0);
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
fn sample_payloads_and_other_categories_compete_for_the_same_total() {
    let banks = AudioBanks::default();
    let memory = banks.memory();
    let samples = clip(16);
    banks.admit([&samples]).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(
        retained > 64,
        "sample registry storage is charged separately from its payload"
    );
    memory.set_limit(None, retained + 16).unwrap();
    let stream = memory.reserve(AudioMemoryCategory::Streams, 16).unwrap();
    assert!(matches!(
        memory.reserve(AudioMemoryCategory::Analysis, 1),
        Err(AudioError::MemoryBudget {
            category: None,
            available: 0,
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained + 16);
    drop(banks);
    assert_eq!(memory.samples().pcm_bytes, 64);
    drop(samples);
    let analysis = memory
        .reserve(AudioMemoryCategory::Analysis, retained)
        .unwrap();
    assert_eq!(memory.samples().pcm_bytes, 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained + 16);
    drop((stream, analysis));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
