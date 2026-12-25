use super::*;
use acacia_animation_core::SlotReplacement;
use acacia_animation3d::clip_source::AnimationClipSource;
use acacia_animation3d::montage::{
    BlendParams, Montage3D, MontageDescriptor, MontageEventDescriptor, MontageInterruption, MontageSectionDescriptor,
    MontageSource,
};
use acacia_asset::{
    AssetKey, AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportAssetDependency,
    ImportExecuteRequest, ImportPrimaryInput, ImportResult, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, hash_file,
};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;
use acacia_curve::Ease;
use acacia_import_core::typed_data::ACACIADATA_IMPORTER_ALGORITHM;
use std::collections::{BTreeMap, HashMap};
use std::fs;

fn analyze_import(request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
    crate::test_support::analyze(&MontageImporter, request)
}

fn execute_import(request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
    crate::test_support::execute(&MontageImporter, request)
}

/// Two sections over one clip, the first leading to the second.
fn descriptor(clip: AssetId, second_end: f32) -> MontageDescriptor {
    let section = |name: &str, start, end, next: Option<&str>, events| MontageSectionDescriptor {
        name: name.into(),
        clip: AnimationClipSource {
            clip_id: clip,
            retarget_map: None,
        },
        clip_start: start,
        clip_end: end,
        next_section: next.map(str::to_owned),
        speed: 1.0,
        events,
    };
    let blend = |duration| BlendParams {
        duration,
        curve: Ease::InQuad,
    };
    MontageDescriptor {
        slot: "upper".into(),
        root_motion: true,
        blend_in: blend(0.25),
        blend_out: blend(0.5),
        blend_out_trigger: 0.125,
        interruption: MontageInterruption {
            replacement: SlotReplacement::Reject,
            on_owner_exit: PlaybackStop::Immediate,
        },
        sections: vec![
            section(
                "A",
                0.0,
                0.5,
                Some("B"),
                vec![MontageEventDescriptor {
                    name: "Hit".into(),
                    start: 0.125,
                    end: 0.25,
                }],
            ),
            section("B", 0.5, second_end, None, Vec::new()),
        ],
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    request: ImportExecuteRequest,
}

/// Imports the montage against a pinned object of a one-second clip.
fn fixture(second_end: f32) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("attack.acaciadata");
    let montage_id = AssetId::new();
    let clip_id = AssetId::new();
    let authored = MontageSource::new(descriptor(clip_id, second_end));
    fs::write(&path, toml::to_string(&authored).unwrap()).unwrap();
    let clip_path = root.join("clip-object");
    fs::write(
        &clip_path,
        acacia_animation3d::asset_codec::encode(&acacia_animation3d::engine::clip_new(AssetId::new(), 1.0, 30.0))
            .unwrap(),
    )
    .unwrap();
    let key = AssetKey::project("assets/attack.acaciadata").unwrap();
    let analyze = ImportAnalyzeRequest::new(
        montage_id,
        key.clone(),
        path.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([
            (key.clone(), montage_id),
            (AssetKey::project("assets/rig.gltf#clip.acaciadata").unwrap(), clip_id),
        ]),
    )
    .unwrap();
    let analysis = analyze_import(&analyze).unwrap();
    // Both sections cut the one clip, and it counts once.
    assert_eq!(analysis.asset_dependencies().iter().collect::<Vec<_>>(), vec![&clip_id]);
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(montage_id, key, hash_file(&path).unwrap()).unwrap(),
        Vec::new(),
        vec![
            ImportAssetDependency::new(clip_id, Some(hash_file(&clip_path).unwrap()), vec![clip_id.to_string()])
                .unwrap(),
        ],
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant(),
            "acacia-animation3d",
            "test",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let request = ImportExecuteRequest::new(
        identity,
        path.to_string_lossy().into_owned(),
        root.join("output").to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
    )
    .unwrap()
    .with_dependency_objects(HashMap::from([(clip_id, clip_path)]))
    .unwrap();
    Fixture { _dir: dir, request }
}

#[test]
fn an_authored_montage_imports_with_everything_it_authored() {
    let fixture = fixture(1.0);
    let result = execute_import(&fixture.request).unwrap();
    fixture.request.validate_result(&result).unwrap();
    assert_eq!(result.outputs.len(), 1);
    let output = &result.outputs[0];
    assert_eq!(output.type_name, MONTAGE_TYPE_NAME);
    assert_eq!(output.dependencies.len(), 1);
    let montage: Montage3D = acacia_animation3d::asset_codec::decode(&fs::read(&output.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation3d::engine::montage_slot(&montage), "upper");
    assert!(acacia_animation3d::engine::montage_root_motion(&montage));
    assert_eq!(acacia_animation3d::engine::montage_blend_in(&montage).duration, 0.25);
    assert_eq!(
        acacia_animation3d::engine::montage_blend_out(&montage).curve,
        Ease::InQuad
    );
    assert_eq!(acacia_animation3d::engine::montage_blend_out_trigger(&montage), 0.125);
    assert_eq!(
        acacia_animation3d::engine::montage_interruption(&montage).replacement,
        SlotReplacement::Reject
    );
    assert_eq!(
        acacia_animation3d::engine::montage_interruption(&montage).on_owner_exit,
        PlaybackStop::Immediate
    );
    assert_eq!(acacia_animation3d::engine::montage_duration(&montage), 1.0);
    let sections = acacia_animation3d::engine::montage_sections(&montage);
    assert_eq!(
        acacia_animation3d::engine::montage_section_next_section(&sections[0]),
        Some("B")
    );
    assert_eq!(
        acacia_animation3d::engine::montage_section_clip_start(&sections[1]),
        0.5
    );
    let hit = &acacia_animation3d::engine::montage_section_tags(&sections[0])[0];
    assert_eq!(
        (
            hit.name.as_str(),
            acacia_animation_core::engine::animation_tag_start_time(hit),
            acacia_animation_core::engine::animation_tag_end_time(hit),
        ),
        ("Hit", 0.125, 0.25)
    );
}

#[test]
fn a_section_cut_past_the_end_of_its_clip_fails_the_import() {
    let fixture = fixture(1.5);
    let error = execute_import(&fixture.request).unwrap_err();
    assert!(error.to_string().contains("attack.acaciadata"), "{error}");
}
