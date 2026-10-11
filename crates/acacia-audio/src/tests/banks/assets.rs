use super::*;
use acacia_core::{Asset, AssetId};
use acacia_loader::Handle;

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(value));
    handle
}

#[test]
fn original_identity_resolves_after_source_handle_is_cleared_and_one_bank_unloads() {
    let banks = AudioBanks::default();
    let first = banks.create("first").unwrap();
    let second = banks.create("second").unwrap();
    let source = loaded(clip(16));
    let identity = source.id();
    let version = Arc::downgrade(&source.get().unwrap());
    banks
        .insert(first, "clip", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    banks
        .insert(second, "shared", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    source.set_missing();
    banks.unload(first).unwrap();
    let retained = banks
        .resolve::<AudioClip>(&identity.to_string())
        .unwrap()
        .unwrap();
    assert_eq!(retained.id(), identity);
    assert!(Arc::ptr_eq(
        &retained.get().unwrap(),
        &version.upgrade().unwrap()
    ));
    assert_eq!(retained.get().unwrap().frames, 16);
    assert!(
        banks
            .resolve::<SnapshotData>(&identity.to_string())
            .unwrap()
            .is_err()
    );
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    banks.unload(second).unwrap();
    assert!(banks.resolve::<AudioClip>(&identity.to_string()).is_none());
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    drop(retained);
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn conflicting_versions_and_duplicate_identity_aliases_reject_without_partial_insertion() {
    let banks = AudioBanks::default();
    let first = banks.create("first").unwrap();
    let second = banks.create("second").unwrap();
    let source = loaded(clip(16));
    banks
        .insert(first, "clip", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    assert!(
        banks
            .insert(first, "alias", AudioBankAsset::try_from(&source).unwrap())
            .is_err()
    );
    assert!(source.reload_with(clip(32)));
    assert!(
        banks
            .insert(second, "new", AudioBankAsset::try_from(&source).unwrap())
            .is_err()
    );
    assert!(banks.asset_names(second).unwrap().is_empty());
    assert_eq!(banks.memory().samples().pcm_bytes, 64);
    banks.unload(first).unwrap();
    banks
        .insert(second, "new", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    assert_eq!(
        banks
            .asset::<AudioClip>(second, "new")
            .unwrap()
            .get()
            .unwrap()
            .frames,
        32
    );
    assert_eq!(banks.memory().samples().pcm_bytes, 128);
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
            &crate::AudioMemory::default(),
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
