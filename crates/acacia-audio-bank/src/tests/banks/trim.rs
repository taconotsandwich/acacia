use super::*;

fn own_clip() -> AudioBankAsset {
    AudioBankAsset::Clip(acacia_core::AssetId::new(), Arc::new(clip(16)))
}

/// An unpinned bank holding `asset` as "tone".
fn unpinned(banks: &AudioBanks, name: &str, asset: AudioBankAsset) -> AudioBankId {
    let id = banks.create(name).unwrap();
    banks.set_pinned(id, false).unwrap();
    banks.insert(id, "tone", asset).unwrap();
    id
}

#[test]
fn resolving_a_bank_entry_makes_its_bank_the_last_trimmed() {
    let banks = AudioBanks::default();
    let older = unpinned(&banks, "older", own_clip());
    let newer = unpinned(&banks, "newer", own_clip());
    banks
        .resolve::<AudioClip>(&format!("bank:{}/tone", older.0))
        .unwrap()
        .unwrap();
    assert_eq!(trim_after_an_unload(&banks, 64).resident_bytes(), 64);
    assert!(banks.info(newer).is_err());
    assert!(banks.info(older).is_ok());
}

#[test]
fn resolving_an_original_identity_marks_every_bank_that_holds_it() {
    let banks = AudioBanks::default();
    let shared = own_clip();
    let identity = shared.id().to_string();
    let first = unpinned(&banks, "first", shared.clone());
    let second = unpinned(&banks, "second", shared);
    let other = unpinned(&banks, "other", own_clip());
    banks.resolve::<AudioClip>(&identity).unwrap().unwrap();
    assert_eq!(trim_after_an_unload(&banks, 64).resident_bytes(), 64);
    assert!(banks.info(other).is_err());
    assert!(banks.info(first).is_ok());
    assert!(banks.info(second).is_ok());
}
