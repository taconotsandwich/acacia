use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemoryCategory, clip::AudioClip};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

type AudioBanks = crate::AudioBanks<acacia_audio_source_graph::MixerHost>;
type AudioBankAsset = crate::AudioBankAsset<acacia_audio_source_graph::MixerHost>;

#[test]
fn bank_names_and_growing_tables_match_retained_allocations() {
    let banks = AudioBanks::default();
    let memory = banks.memory();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut ids = [None; 9];
    let operations = measure_memory_operations(|| {
        for (slot, name) in ids.iter_mut().zip([
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
        ]) {
            *slot = Some(banks.create(name).unwrap());
        }
    });
    assert!(operations.allocated_bytes > 0);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    for id in ids.into_iter().flatten() {
        banks.unload(id).unwrap();
    }
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn bank_creation_refusal_allocates_nothing_and_leaves_existing_banks() {
    let banks = AudioBanks::default();
    let memory = banks.memory();
    let id = banks.create("existing").unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained)
        .unwrap();
    assert_eq!(
        measure_memory_operations(|| {
            assert!(matches!(
                banks.create("refused"),
                Err(AudioError::MemoryBudget { .. })
            ));
        }),
        MemoryOperations::default()
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(banks.list().len(), 1);
    assert_eq!(banks.info(id).unwrap().name, "existing");
    banks.unload(id).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn shared_asset_owner_and_entry_tables_release_after_the_last_bank() {
    let banks = AudioBanks::default();
    let memory = banks.memory();
    let source = Arc::new(AudioClip::buffered(
        [0.25; 16].into(),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    ));
    let asset = AudioBankAsset::Clip(acacia_core::AssetId::new(), source.clone());
    memory.admit([source.as_ref()]).unwrap();
    let sample_storage = memory.usage(None).reserved_bytes;
    let first = banks.create("first").unwrap();
    let second = banks.create("second").unwrap();
    let before = memory.usage(None).reserved_bytes;
    let operations = measure_memory_operations(|| {
        banks.insert(first, "voice", asset.clone()).unwrap();
        banks.insert(second, "same voice", asset.clone()).unwrap();
    });
    assert_eq!(
        memory.usage(None).reserved_bytes - before,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    assert_eq!(memory.samples().pcm_bytes, 64);
    let retained = memory.usage(None).reserved_bytes;
    memory
        .set_limit(
            Some(AudioMemoryCategory::Dsp),
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        )
        .unwrap();
    assert!(matches!(
        banks.insert(
            first,
            "another",
            AudioBankAsset::Clip(acacia_core::AssetId::new(), source.clone())
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(banks.asset_names(first).unwrap(), ["voice"]);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    banks.unload(first).unwrap();
    assert_eq!(banks.asset_names(second).unwrap(), ["same voice"]);
    banks.unload(second).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, sample_storage);
    drop((asset, source));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
