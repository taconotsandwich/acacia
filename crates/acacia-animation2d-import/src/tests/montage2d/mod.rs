use super::*;
use acacia_animation_core::SlotReplacement;
use acacia_animation2d::montage::{
    BlendParams2D, Montage2DDescriptor, Montage2DEventDescriptor, Montage2DSectionDescriptor, Montage2DSource,
    MontageInterruption2D, decode_montage_2d,
};
use acacia_animation2d::tracks::{ANIMATION_CLIP_2D_FORMAT_VERSION, StoredAnimationClip2D, encode_animation_clip_2d};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportExecuteRequest, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_file,
};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackStop;
use acacia_import_core::typed_data::ACACIADATA_IMPORTER_ALGORITHM;
use std::collections::HashMap;
use std::fs;

fn descriptor(clip: AssetId, second_end: f32) -> Montage2DDescriptor {
    Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.125,
        interruption: MontageInterruption2D {
            replacement: SlotReplacement::Reject,
            on_owner_exit: PlaybackStop::Immediate,
        },
        sections: vec![
            Montage2DSectionDescriptor {
                name: "A".into(),
                clip,
                clip_start: 0.0,
                clip_end: 0.5,
                next_section: Some("B".into()),
                speed: 1.0,
                events: vec![Montage2DEventDescriptor {
                    name: "Hit".into(),
                    start: 0.125,
                    end: 0.25,
                }],
            },
            Montage2DSectionDescriptor {
                name: "B".into(),
                clip,
                clip_start: 0.5,
                clip_end: second_end,
                next_section: None,
                speed: 1.0,
                events: Vec::new(),
            },
        ],
    }
}

#[test]
fn montage_2d_importer_compiles_sections_and_rejects_out_of_range_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let clip_id = AssetId::new();
    let clip_path = root.join("clip.bin");
    let clip_bytes = encode_animation_clip_2d(&StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "attack".into(),
        skeleton: AssetId::NIL,
        duration: 1.0,
        timelines: Vec::new(),
        tags: Vec::new(),
        sync_markers: Vec::new(),
    })
    .unwrap();
    fs::write(&clip_path, clip_bytes).unwrap();

    let run = |name: &str, second_end: f32| {
        let path = root.join(name);
        let montage_id = AssetId::new();
        let authored = Montage2DSource::new(descriptor(clip_id, second_end));
        let text = toml::to_string(&authored).unwrap();
        fs::write(&path, &text).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let source = AcaciaDataSource::parse(&path_str, &text).unwrap();
        let refs = Montage2DImporter.references(source).unwrap();
        assert_eq!(refs.len(), 1);
        let key = AssetKey::project(format!("assets/{name}")).unwrap();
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
                "montage2d",
                "acacia-animation2d",
                "test",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        let out_dir = root.join(format!("out-{name}"));
        fs::create_dir_all(&out_dir).unwrap();
        let request = ImportExecuteRequest::new(
            identity,
            path_str.clone(),
            out_dir.to_string_lossy().into_owned(),
            root.to_string_lossy().into_owned(),
        )
        .unwrap()
        .with_dependency_objects(HashMap::from([(clip_id, clip_path.clone())]))
        .unwrap();
        let source = AcaciaDataSource::parse(&path_str, &text).unwrap();
        Montage2DImporter.execute(&request, source)
    };

    let result = run("valid.acaciadata", 1.0).expect("valid montage imports");
    assert_eq!(result.outputs.len(), 1);
    let out_bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_montage_2d(&out_bytes).expect("decode output montage");
    assert_eq!(acacia_animation2d::engine::montage_2d_slot(&decoded), "upper");
    let sections = acacia_animation2d::engine::montage_2d_sections(&decoded);
    assert_eq!(sections.len(), 2);
    assert_eq!(
        acacia_animation2d::engine::montage_2d_section_next_section(&sections[0]),
        Some("B")
    );

    assert!(
        run("overlong.acaciadata", 1.5).is_err(),
        "section end past clip duration must fail import"
    );
}
