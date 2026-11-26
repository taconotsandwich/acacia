use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioClipData;

#[test]
fn leases_protect_entries_and_defer_unload_until_the_last_release() {
    let banks = AudioBanks::default();
    let id = banks.create("retained").unwrap();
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
    banks.set_pinned(id, false).unwrap();
    let first = banks.retain(id).unwrap();
    let second = banks.retain(id).unwrap();
    assert_eq!(first.bank(), id);
    assert_eq!(banks.info(id).unwrap().residency_leases, 2);
    assert_eq!(banks.trim(0).pcm_bytes, 64);
    assert!(banks.remove_asset(id, "tone").is_err());
    banks.unload(id).unwrap();
    banks.unload(id).unwrap();
    assert!(banks.info(id).unwrap().unloading);
    assert!(banks.retain(id).is_err());
    assert!(
        banks
            .insert(
                id,
                "late",
                crate::AudioBankAsset::Clip(
                    acacia_core::AssetId::new(),
                    std::sync::Arc::new(clip(1).clone())
                )
            )
            .is_err()
    );
    assert!(banks.create("retained").is_err());
    let external = banks.asset::<AudioClip>(id, "tone").unwrap();
    drop(first);
    assert_eq!(banks.info(id).unwrap().residency_leases, 1);
    assert_eq!(banks.trim(0).pcm_bytes, 64);
    drop(second);
    assert!(banks.info(id).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    drop(external);
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
    assert_ne!(banks.create("retained").unwrap(), id);
    assert!(banks.retain(id).is_err());
}

#[test]
fn lease_owns_residency_even_after_the_registry_owner_is_dropped() {
    let banks = AudioBanks::default();
    let id = banks.create("lifetime").unwrap();
    let source = clip(8);
    let AudioClipData::Buffer(samples) = &source.data else {
        unreachable!()
    };
    let payload = Arc::downgrade(samples);
    banks
        .insert(
            id,
            "tone",
            crate::AudioBankAsset::Clip(
                acacia_core::AssetId::new(),
                std::sync::Arc::new(source.clone()),
            ),
        )
        .unwrap();
    let lease = banks.retain(id).unwrap();
    drop(source);
    drop(banks);
    assert!(payload.upgrade().is_some());
    drop(lease);
    assert!(payload.upgrade().is_none());
}

#[test]
fn cross_thread_release_preserves_other_leases_and_releases_the_pending_bank() {
    let banks = AudioBanks::default();
    let id = banks.create("threads").unwrap();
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
    let first = banks.retain(id).unwrap();
    let second = banks.retain(id).unwrap();
    banks.unload(id).unwrap();
    std::thread::spawn(move || drop(first)).join().unwrap();
    assert_eq!(banks.info(id).unwrap().residency_leases, 1);
    assert_eq!(banks.memory().samples().pcm_bytes, 16);
    std::thread::spawn(move || drop(second)).join().unwrap();
    assert!(banks.list().is_empty());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}
