use crate::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemoryCategory, clip::AudioClip, clip::AudioCodec};

use std::sync::Arc;

type AudioBanks = crate::AudioBanks<acacia_audio_source_graph::MixerHost>;
type AudioBankAsset = crate::AudioBankAsset<acacia_audio_source_graph::MixerHost>;

#[path = "banks/assets.rs"]
mod assets;
#[path = "banks/residency.rs"]
mod residency;
#[path = "banks/trim.rs"]
mod trim;

fn clip(frames: usize) -> AudioClip {
    AudioClip::buffered(
        vec![0.25; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    )
}

/// Trim to `target` once an idle bank's unload is seen to free it. Trim
/// removes banks until the target is met, so a registry that kept the banks
/// it removes would trim forever instead of failing.
fn trim_after_an_unload(banks: &AudioBanks, target: u64) -> u64 {
    let idle = banks.create("idle before a trim").unwrap();
    banks.unload(idle).unwrap();
    assert!(banks.info(idle).is_err(), "an idle bank's unload frees it at once");
    banks.trim(target)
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
            crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(source.clone())),
        )
        .unwrap();
    banks
        .insert(
            second,
            "same allocation",
            crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(source.clone())),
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
            crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(a.clone())),
        )
        .unwrap();
    assert!(
        banks
            .insert(
                id,
                "b",
                crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(b.clone()))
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
                crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(b.clone()))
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
            crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(clip(4).clone())),
        )
        .unwrap();
    let snapshot = banks.asset::<AudioClip>(id, "tone").unwrap();
    assert!(acacia_loader::engine::handle_reload_with(&snapshot, clip(1024)));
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
    acacia_loader::engine::handle_set_missing(&snapshot);
    assert!(banks.asset::<AudioClip>(id, "tone").unwrap().get().is_some());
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
                crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(clip(16).clone())),
            )
            .unwrap();
    }
    banks.set_pinned(a, false).unwrap();
    banks.set_pinned(b, false).unwrap();
    let retained = banks.asset::<AudioClip>(a, "tone").unwrap();
    assert_eq!(trim_after_an_unload(&banks, 128), 128);
    assert!(banks.info(b).is_err());
    assert!(banks.info(a).is_ok());
    assert_eq!(banks.trim(0), 128);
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
    let source = acacia_audio_core::engine::streaming_encoded_clip(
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
            crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(source.clone())),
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
                crate::AudioBankAsset::Clip(acacia_core::AssetId::new(), std::sync::Arc::new(source.clone()))
            )
            .is_err()
    );
    drop(source);
    assert_eq!(banks.memory().samples().encoded_bytes, 128);
    drop(bytes);
    assert_eq!(banks.memory().samples().encoded_bytes, 0);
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
    let analysis = memory.reserve(AudioMemoryCategory::Analysis, retained).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained + 16);
    drop((stream, analysis));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
