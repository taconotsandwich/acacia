use super::*;
use crate::acaciadata_importer::retarget::{RETARGET_MAP_ACTION, RETARGET_MAP_TYPE_NAME};
use acacia_animation3d::retarget::{
    BonePath, RetargetBoneMapping, RetargetMap, RetargetMapDescriptor, RetargetMapSource,
    RetargetTranslation, UnmappedBonePolicy,
};
use acacia_animation3d::skeleton::{BoneTransform, Skeleton};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_file,
};
use std::collections::{BTreeMap, HashMap};

fn skeleton(length: f32) -> Skeleton {
    Skeleton::new(
        vec!["root".into(), "joint".into()],
        vec![-1, 0],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: glam::Vec3::Y * length,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![glam::Mat4::IDENTITY; 2],
    )
}

struct Fixture {
    _dir: tempfile::TempDir,
    request: ImportExecuteRequest,
    target_path: std::path::PathBuf,
}

fn fixture(missing_joint: bool) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("retarget.acaciadata");
    let map_id = AssetId::new();
    let source_id = AssetId::new();
    let target_id = AssetId::new();
    let source = RetargetMapSource::new(RetargetMapDescriptor {
        source_skeleton: source_id,
        target_skeleton: target_id,
        mappings: [vec!["root"], vec!["root", "joint"]]
            .into_iter()
            .map(|names| RetargetBoneMapping {
                source: BonePath::new(names.clone()),
                target: if missing_joint && names.len() == 2 {
                    BonePath::new(["root", "absent"])
                } else {
                    BonePath::new(names)
                },
                optional: false,
                translation: RetargetTranslation::RestPose,
                relative_scale: false,
            })
            .collect(),
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 2.0,
        root_motion: None,
    });
    fs::write(&path, toml::to_string(&source).unwrap()).unwrap();
    let source_path = root.join("source-object");
    let target_path = root.join("target-object");
    fs::write(
        &source_path,
        acacia_animation3d::asset_codec::encode(&skeleton(1.0)).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_path,
        acacia_animation3d::asset_codec::encode(&skeleton(2.0)).unwrap(),
    )
    .unwrap();
    let key = AssetKey::project("assets/retarget.acaciadata").unwrap();
    let analyze = ImportAnalyzeRequest::new(
        map_id,
        key.clone(),
        path.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([
            (key.clone(), map_id),
            (
                AssetKey::project("assets/source.fbx#skeleton.acaciadata").unwrap(),
                source_id,
            ),
            (
                AssetKey::project("assets/target.fbx#skeleton.acaciadata").unwrap(),
                target_id,
            ),
        ]),
    )
    .unwrap();
    let analysis = AcaciaDataImporter::default().analyze(&analyze).unwrap();
    assert_eq!(analysis.asset_dependencies().len(), 2);
    assert!(analysis.asset_dependencies().contains(&source_id));
    assert!(analysis.asset_dependencies().contains(&target_id));
    assert!(analysis.action_variant().contains(RETARGET_MAP_ACTION));
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(map_id, key, hash_file(&path).unwrap()).unwrap(),
        Vec::new(),
        [(source_id, &source_path), (target_id, &target_path)]
            .into_iter()
            .map(|(id, path)| {
                ImportAssetDependency::new(id, Some(hash_file(path).unwrap()), vec![id.to_string()])
                    .unwrap()
            })
            .collect(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant(),
            "acacia-import",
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
    .with_dependency_objects(HashMap::from([
        (source_id, source_path),
        (target_id, target_path.clone()),
    ]))
    .unwrap();
    Fixture {
        _dir: dir,
        request,
        target_path,
    }
}

#[test]
fn authored_retarget_map_import_compiles_against_pinned_skeleton_objects() {
    let fixture = fixture(false);
    let result = AcaciaDataImporter::default()
        .execute(&fixture.request, &mut ())
        .unwrap();
    fixture.request.validate_result(&result).unwrap();
    assert_eq!(result.outputs.len(), 1);
    let output = &result.outputs[0];
    assert_eq!(output.type_name, RETARGET_MAP_TYPE_NAME);
    assert_eq!(output.dependencies.len(), 2);
    let map: RetargetMap =
        acacia_animation3d::asset_codec::decode(&fs::read(&output.output_path).unwrap()).unwrap();
    map.validate_skeletons(&skeleton(1.0), &skeleton(2.0))
        .unwrap();
    assert_eq!(map.bindings().len(), 2);
}

#[test]
fn retarget_import_reports_invalid_paths_and_changed_objects() {
    let fixture = fixture(true);
    let error = AcaciaDataImporter::default()
        .execute(&fixture.request, &mut ())
        .unwrap_err();
    assert!(error.to_string().contains("absent"), "{error}");
    let fixture = self::fixture(false);
    fs::write(&fixture.target_path, b"changed").unwrap();
    let error = AcaciaDataImporter::default()
        .execute(&fixture.request, &mut ())
        .unwrap_err();
    assert!(
        error.to_string().contains("object digest changed"),
        "{error}"
    );
}

#[test]
fn retarget_import_requires_the_animation_package() {
    let fixture = fixture(false);
    let error = AcaciaDataImporter::for_packages(false, false, false, false)
        .execute(&fixture.request, &mut ())
        .unwrap_err();
    assert!(error.to_string().contains("acacia-animation3d"), "{error}");
}
