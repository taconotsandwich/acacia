use acacia_audio_core::clip::AudioClip;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_source_graph::GraphPin;
use acacia_audio_source_graph::SourceGraphOptions;

use super::*;
use crate::bank::dependencies::AudioBanksInternal as _;
use crate::bank::inspection::AudioBanksInternal as _;
use acacia_audio_mixer::event::snapshot::SnapshotData;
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

fn surface(occlusion: f32) -> acacia_audio_spatial::schema::AudioSurfaceMaterial {
    acacia_audio_spatial::schema::AudioSurfaceMaterial {
        name: "Wall".into(),
        transmission: acacia_audio_spatial::spatial::occlusion::OcclusionParams {
            occlusion,
            obstruction: 0.0,
        },
        absorption: [0.0; 3],
    }
}

#[test]
fn a_surface_material_is_a_bank_asset_under_its_original_identity() {
    use crate::AudioBankAssetKind;
    use acacia_audio_spatial::schema::AudioSurfaceMaterial;

    let banks = AudioBanks::default();
    let bank = banks.create("walls").unwrap();
    let source = loaded(surface(0.5));
    let untyped = acacia_loader::UntypedHandle::from_typed(&source);
    banks
        .insert(bank, "wall", AudioBankAsset::try_from(&untyped).unwrap())
        .unwrap();
    assert_eq!(
        banks.asset_kind(bank, "wall").unwrap(),
        AudioBankAssetKind::SurfaceMaterial
    );
    assert_eq!(AudioBankAssetKind::SurfaceMaterial as u8, 5);
    let held = banks.asset::<AudioSurfaceMaterial>(bank, "wall").unwrap();
    assert_eq!(held.id(), source.id());
    assert_eq!(*held.get().unwrap(), surface(0.5));
    let resolved = banks
        .resolve::<AudioSurfaceMaterial>(&source.id().to_string())
        .unwrap()
        .unwrap();
    assert_eq!(*resolved.get().unwrap(), surface(0.5));
    assert!(banks.asset::<AudioClip>(bank, "wall").is_err());

    let other = banks.create("other").unwrap();
    let conflict = AudioBankAsset::SurfaceMaterial(source.id(), Arc::new(surface(0.75)));
    assert!(banks.insert(other, "wall", conflict).is_err());
    let same = AudioBankAsset::try_from(&source).unwrap();
    banks.insert(other, "wall", same).unwrap();
}

#[test]
fn an_invalid_surface_material_is_refused() {
    let banks = AudioBanks::default();
    let bank = banks.create("walls").unwrap();
    let asset = AudioBankAsset::SurfaceMaterial(AssetId::new(), Arc::new(surface(2.0)));
    assert!(banks.insert(bank, "wall", asset).is_err());
    assert!(banks.asset_names(bank).unwrap().is_empty());
}

#[test]
fn the_closure_of_a_surface_material_retains_its_bank() {
    let banks = AudioBanks::default();
    let walls = banks.create("walls").unwrap();
    let material = AudioBankAsset::SurfaceMaterial(AssetId::new(), Arc::new(surface(0.5)));
    let identity = material.id().to_string();
    let version = match &material {
        AudioBankAsset::SurfaceMaterial(_, value) => Arc::downgrade(value),
        _ => unreachable!(),
    };
    banks.insert(walls, "wall", material).unwrap();

    let leases = banks.retain_references([identity.as_str()], &[]).unwrap();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].bank(), walls);
    banks.unload(walls).unwrap();
    assert!(banks.info(walls).unwrap().unloading);
    assert!(version.upgrade().is_some(), "a lease holds the material");
    drop(leases);
    assert!(banks.list().is_empty());
    assert!(version.upgrade().is_none(), "the last lease releases it");
}

#[test]
fn a_language_document_reaches_a_surface_material_in_its_closure() {
    use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariants};
    use acacia_audio_spatial::schema::AudioSurfaceMaterial;

    let banks = AudioBanks::default();
    let documents = banks.create("documents").unwrap();
    let walls = banks.create("walls").unwrap();
    let material = AudioBankAsset::SurfaceMaterial(AssetId::new(), Arc::new(surface(0.5)));
    let target = material.id().to_string();
    banks.insert(walls, "wall", material).unwrap();
    let document = AudioBankAsset::LanguageVariants(
        AssetId::new(),
        Arc::new(AudioLanguageVariants {
            reference: target.clone(),
            variants: vec![AudioLanguageVariant {
                language: "de".into(),
                reference: target,
            }],
        }),
    );
    let identity = document.id().to_string();
    banks.insert(documents, "document", document).unwrap();

    let resolved = banks
        .resolve::<AudioSurfaceMaterial>(&identity)
        .unwrap()
        .unwrap();
    assert_eq!(*resolved.get().unwrap(), surface(0.5));
    let leases = banks.retain_references([identity.as_str()], &[]).unwrap();
    assert_eq!(leases.len(), 2);
    assert!(leases.iter().any(|lease| lease.bank() == walls));
}

#[test]
fn inspection_lists_a_surface_material_with_the_bank_assets() {
    let banks = AudioBanks::default();
    let walls = banks.create("walls").unwrap();
    let source = loaded(surface(0.5));
    banks
        .insert(walls, "wall", AudioBankAsset::try_from(&source).unwrap())
        .unwrap();
    let (infos, assets) = banks.inspect();
    assert_eq!(infos[0].asset_count, 1);
    assert_eq!(assets.len(), 1, "{assets:?}");
    assert_eq!(assets[0].id, source.id());
    assert_eq!(assets[0].name, "wall");
    assert_eq!(assets[0].kind, crate::AudioBankAssetKind::SurfaceMaterial);
}
