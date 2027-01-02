use super::*;
use crate::{AudioBank, AudioBanksInternal as _};
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

type AudioBanks = crate::AudioBanks<acacia_audio_source_graph::MixerHost>;
type AudioBankAsset = crate::AudioBankAsset<acacia_audio_source_graph::MixerHost>;

fn fixture() -> (AudioBanks, AudioBank, String, AudioBankAsset) {
    let banks = AudioBanks::default();
    let id = banks.create("voices").unwrap();
    let source = AudioClip::buffered([0.25; 16].into(), 48_000, 1, 16, 16.0 / 48_000.0);
    let asset = AudioBankAsset::Clip(acacia_core::AssetId::new(), Arc::new(source));
    banks.insert(id, "voice", asset.clone()).unwrap();
    let reference = banks.asset_reference(id, "voice").unwrap();
    (banks, id, reference, asset)
}

#[test]
fn dependency_leases_account_for_retained_allocations_and_last_owner() {
    let (banks, id, reference, asset) = fixture();
    let memory = banks.memory();
    let before = memory.usage(None).reserved_bytes;
    let mut leases = None;
    let operations = measure_memory_operations(|| {
        leases = Some(banks.retain_references([reference.as_str()], &[]).unwrap());
    });
    let leases = leases.unwrap();
    assert_eq!(leases.len(), 1);
    assert_eq!(banks.info(id).unwrap().residency_leases, 1);
    assert_eq!(
        memory.usage(None).reserved_bytes - before,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    banks.unload(id).unwrap();
    let inherited = banks.retain_references([reference.as_str()], &leases).unwrap();
    assert!(Arc::ptr_eq(&leases[0], &inherited[0]));
    assert_eq!(banks.info(id).unwrap().residency_leases, 1);
    drop(leases);
    assert!(banks.info(id).unwrap().unloading);
    drop(inherited);
    assert!(banks.list().is_empty());
    assert_eq!(memory.samples().pcm_bytes, 64);
    drop(asset);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn dependency_budget_refusal_never_increments_a_lease_or_leaks_preparation() {
    let (banks, id, reference, _asset) = fixture();
    let memory = banks.memory();
    let before = memory.usage(None).reserved_bytes;
    let mut leases = None;
    let operations = measure_memory_operations(|| {
        leases = Some(banks.retain_references([reference.as_str()], &[]).unwrap());
    });
    drop(leases);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    for spare in [0, 1, 32, operations.peak_live_bytes - 1] {
        memory.set_limit(None, before + spare).unwrap();
        let failed = measure_memory_operations(|| {
            assert!(matches!(
                banks.retain_references([reference.as_str()], &[]),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(failed.allocated_bytes, failed.deallocated_bytes);
        assert_eq!(banks.info(id).unwrap().residency_leases, 0);
        assert_eq!(memory.usage(None).reserved_bytes, before);
    }
    memory.set_limit(None, before + operations.peak_live_bytes).unwrap();
    let leases = banks.retain_references([reference.as_str()], &[]).unwrap();
    assert_eq!(banks.info(id).unwrap().residency_leases, 1);
    drop(leases);
    banks.remove_asset(id, "voice").unwrap();
}

#[test]
fn ordinary_asset_references_need_no_bank_storage() {
    let banks = AudioBanks::default();
    let memory = banks.memory();
    memory.set_limit(None, 0).unwrap();
    let id = acacia_core::AssetId::new().to_string();
    assert_eq!(
        measure_memory_operations(|| {
            let leases = banks
                .retain_references(["project://voice.wav", id.as_str()], &[])
                .unwrap();
            assert!(leases.is_empty());
        }),
        MemoryOperations::default()
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
