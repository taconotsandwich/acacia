use super::*;
use crate::acaciadata_importer::retarget::{RETARGET_MAP_ACTION, RETARGET_MAP_TYPE_NAME};
use acacia_animation3d::pose::PoseBuffer;
use acacia_animation3d::retarget::{
    BonePath, RetargetBoneMapping, RetargetChain, RetargetChainMapping, RetargetGoal,
    RetargetGoalSpace, RetargetMap, RetargetMapDescriptor, RetargetMapSource, RetargetScratch,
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

/// A single chain of `names` with unit segments up +Y.
fn chain_skeleton(names: &[&str]) -> Skeleton {
    let count = names.len();
    Skeleton::new(
        names.iter().map(|name| name.to_string()).collect(),
        (-1..count as i16 - 1).collect(),
        vec![
            BoneTransform {
                translation: glam::Vec3::Y,
                ..BoneTransform::IDENTITY
            };
            count
        ],
        vec![glam::Mat4::IDENTITY; count],
    )
}

struct Fixture {
    _dir: tempfile::TempDir,
    request: ImportExecuteRequest,
    target_path: std::path::PathBuf,
}

fn fixture(missing_joint: bool) -> Fixture {
    let descriptor = RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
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
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 2.0,
        root_motion: None,
    };
    fixture_with(descriptor, &skeleton(1.0), &skeleton(2.0))
}

/// Imports `descriptor` against pinned objects of `source` and `target`.
fn fixture_with(
    descriptor: RetargetMapDescriptor,
    source: &Skeleton,
    target: &Skeleton,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("retarget.acaciadata");
    let map_id = AssetId::new();
    let source_id = descriptor.source_skeleton;
    let target_id = descriptor.target_skeleton;
    let authored = RetargetMapSource::new(descriptor);
    fs::write(&path, toml::to_string(&authored).unwrap()).unwrap();
    let source_path = root.join("source-object");
    let target_path = root.join("target-object");
    fs::write(
        &source_path,
        acacia_animation3d::asset_codec::encode(source).unwrap(),
    )
    .unwrap();
    fs::write(
        &target_path,
        acacia_animation3d::asset_codec::encode(target).unwrap(),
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
    let analysis = AcaciaDataImporter::test_default()
        .analyze(&analyze)
        .unwrap();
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
    let result = AcaciaDataImporter::test_default()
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
    let error = AcaciaDataImporter::test_default()
        .execute(&fixture.request, &mut ())
        .unwrap_err();
    assert!(error.to_string().contains("absent"), "{error}");
    let fixture = self::fixture(false);
    fs::write(&fixture.target_path, b"changed").unwrap();
    let error = AcaciaDataImporter::test_default()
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
    let error = AcaciaDataImporter::test_with_packages(false, false, false, false, false)
        .execute(&fixture.request, &mut ())
        .unwrap_err();
    assert!(error.to_string().contains("acacia-animation3d"), "{error}");
}

#[test]
fn authored_chains_round_trip_through_toml_and_blend_after_import() {
    let source = chain_skeleton(&["root", "spine", "head"]);
    let target = chain_skeleton(&["root", "spine", "chest", "head"]);
    let chain = |tip: &[&str]| RetargetChain {
        root: BonePath::new(["root"]),
        tip: BonePath::new(tip.iter().copied()),
    };
    let descriptor = RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: Vec::new(),
        chains: vec![RetargetChainMapping {
            source: chain(&["root", "spine", "head"]),
            target: chain(&["root", "spine", "chest", "head"]),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
            goal: None,
        }],
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    };
    let text = toml::to_string(&RetargetMapSource::new(descriptor.clone())).unwrap();
    assert_eq!(
        toml::from_str::<RetargetMapSource>(&text).unwrap().map,
        descriptor
    );
    let mut plain = descriptor.clone();
    plain.chains.clear();
    let text = toml::to_string(&RetargetMapSource::new(plain.clone())).unwrap();
    assert!(!text.contains("chains"), "{text}");
    assert_eq!(
        toml::from_str::<RetargetMapSource>(&text).unwrap().map,
        plain
    );

    let fixture = fixture_with(descriptor, &source, &target);
    let result = AcaciaDataImporter::test_default()
        .execute(&fixture.request, &mut ())
        .unwrap();
    fixture.request.validate_result(&result).unwrap();
    let map: RetargetMap =
        acacia_animation3d::asset_codec::decode(&fs::read(&result.outputs[0].output_path).unwrap())
            .unwrap();
    assert_eq!(map.bindings().len(), 4);
    // Source rest parameters are 0, 1/2, 1 and target ones 0, 1/3, 2/3, 1,
    // so the spine takes 2/3 of the source spine and the chest the rest.
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[1].rotation = glam::Quat::from_rotation_z(0.6);
    let mut output = PoseBuffer::new(0);
    map.bind(&source, &target)
        .unwrap()
        .apply(&pose, &mut output, &mut RetargetScratch::default())
        .unwrap();
    for (bone, angle) in [(0, 0.0), (1, 0.4), (2, 0.2), (3, 0.0)] {
        let expected = glam::Quat::from_rotation_z(angle);
        let rotation = output.transforms[bone].rotation;
        assert!(
            rotation.abs_diff_eq(expected, 1e-3) || rotation.abs_diff_eq(-expected, 1e-3),
            "bone {bone}: {rotation:?}"
        );
    }
}

fn model_position(skeleton: &Skeleton, pose: &PoseBuffer, mut bone: usize) -> glam::Vec3 {
    let mut position = glam::Vec3::ZERO;
    loop {
        position = pose.transforms[bone].to_mat4().transform_point3(position);
        match usize::try_from(skeleton.parent_indices[bone]) {
            Ok(parent) => bone = parent,
            Err(_) => return position,
        }
    }
}

#[test]
fn authored_chain_goals_round_trip_through_toml_and_reach_after_import() {
    let names = ["root", "hip", "knee", "foot"];
    let source = chain_skeleton(&names);
    let mut target = chain_skeleton(&names);
    target.rest_pose[2].translation = glam::Vec3::Y * 0.6;
    target.rest_pose[3].translation = glam::Vec3::Y * 1.4;
    let leg = RetargetChain {
        root: BonePath::new(["root", "hip"]),
        tip: BonePath::new(names),
    };
    let descriptor = RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![RetargetBoneMapping {
            source: BonePath::new(["root"]),
            target: BonePath::new(["root"]),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
        }],
        chains: vec![RetargetChainMapping {
            source: leg.clone(),
            target: leg,
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
            goal: Some(RetargetGoal {
                space: RetargetGoalSpace::Model,
                weight: 1.0,
            }),
        }],
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    };
    let text = toml::to_string(&RetargetMapSource::new(descriptor.clone())).unwrap();
    assert!(text.contains("goal"), "{text}");
    assert_eq!(
        toml::from_str::<RetargetMapSource>(&text).unwrap().map,
        descriptor
    );
    let mut plain = descriptor.clone();
    plain.chains[0].goal = None;
    let text = toml::to_string(&RetargetMapSource::new(plain.clone())).unwrap();
    assert!(!text.contains("goal"), "{text}");
    assert_eq!(
        toml::from_str::<RetargetMapSource>(&text).unwrap().map,
        plain
    );

    let fixture = fixture_with(descriptor, &source, &target);
    let result = AcaciaDataImporter::test_default()
        .execute(&fixture.request, &mut ())
        .unwrap();
    fixture.request.validate_result(&result).unwrap();
    let map: RetargetMap =
        acacia_animation3d::asset_codec::decode(&fs::read(&result.outputs[0].output_path).unwrap())
            .unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[1].rotation = glam::Quat::from_rotation_z(0.4);
    pose.transforms[2].rotation = glam::Quat::from_rotation_z(-1.2);
    let goal = model_position(&source, &pose, 3);
    let foot = |map: &RetargetMap| {
        let mut output = PoseBuffer::new(0);
        map.bind(&source, &target)
            .unwrap()
            .apply(&pose, &mut output, &mut RetargetScratch::default())
            .unwrap();
        model_position(&target, &output, 3)
    };
    assert!(foot(&map).distance(goal) < 1e-4, "{}", foot(&map));
    // The copied rotations alone miss the source foot.
    let plain = plain.compile(&source, &target).unwrap();
    assert!(foot(&plain).distance(goal) > 0.1, "{}", foot(&plain));
}
