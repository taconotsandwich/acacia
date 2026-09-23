use super::*;
use crate::acaciadata_importer::motion_database::MOTION_DATABASE_ACTION;
use acacia_animation3d::asset_codec;
use acacia_animation3d::clip::{AnimationClip3D, LoopMode, RootMotionTrack};
use acacia_animation3d::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use acacia_animation3d::motion_matching::builder::{
    BUILDER_VERSION, MotionDatabaseBuildConfig, build_database,
};
use acacia_animation3d::motion_matching::database::{MotionDatabase, MotionDatabaseLoader};
use acacia_animation3d::motion_matching::features::FeatureWeights;
use acacia_animation3d::motion_matching::query::query_database;
use acacia_animation3d::motion_matching::source::{
    MotionDatabaseClip, MotionDatabaseRetarget, MotionDatabaseSource,
};
use acacia_animation3d::retarget::{
    BonePath, RetargetBoneMapping, RetargetMap, RetargetMapDescriptor, RetargetTranslation,
    UnmappedBonePolicy,
};
use acacia_animation3d::skeleton::{BoneTransform, Skeleton};
use acacia_animation3d::{
    AnimationCurve, BoneTrack, ClipSource, InterpolationMode, Keyframe, LoadedClipSource,
};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, hash_file,
};
use acacia_core::Asset;
use acacia_loader::{AssetLoader, LoadContext};
use glam::{Quat, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

fn skeleton(leg: f32) -> Skeleton {
    Skeleton::new(
        vec!["root".into(), "foot".into()],
        vec![-1, 0],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: Vec3::NEG_Y * leg,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![glam::Mat4::IDENTITY; 2],
    )
}

fn curve<T: serde::Serialize>(from: T, to: T, duration: f32) -> AnimationCurve<T> {
    AnimationCurve::new(
        vec![
            Keyframe {
                time: 0.0,
                value: from,
            },
            Keyframe {
                time: duration,
                value: to,
            },
        ],
        InterpolationMode::Linear,
    )
}

/// A clip moving its root bone from the origin to `end`.
fn clip(skeleton: AssetId, duration: f32, end: Vec3, loop_mode: LoopMode) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton, duration, 30.0);
    clip.loop_mode = loop_mode;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: curve(Vec3::ZERO, end, duration),
        rotations: curve(Quat::IDENTITY, Quat::IDENTITY, duration),
        scales: curve(Vec3::ONE, Vec3::ONE, duration),
    });
    clip
}

fn config(pose_bones: &[&str]) -> MotionDatabaseBuildConfig {
    MotionDatabaseBuildConfig {
        sample_rate: 10.0,
        pose_bones: pose_bones.iter().map(|bone| bone.to_string()).collect(),
        trajectory_times: vec![0.2, 0.4],
        weights: FeatureWeights::default(),
    }
}

/// A looping walk authored on the database skeleton, and a run authored on a
/// shorter-legged skeleton that reaches the database through a retarget map.
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    path: String,
    database: AssetId,
    target: AssetId,
    from: AssetId,
    walk: AssetId,
    run: AssetId,
    map: AssetId,
    objects: HashMap<AssetId, PathBuf>,
    project: BTreeMap<AssetKey, AssetId>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let [database, target, from, walk, run, map] = std::array::from_fn(|_| AssetId::new());
        let mut fixture = Self {
            _dir: dir,
            path: root
                .join("locomotion.acaciadata")
                .to_string_lossy()
                .into_owned(),
            root,
            database,
            target,
            from,
            walk,
            run,
            map,
            objects: HashMap::new(),
            project: BTreeMap::from([(Self::key(), database)]),
        };
        fixture.add_object("target", target, &skeleton(1.0));
        fixture.add_object("from", from, &skeleton(0.5));
        fixture.add_object("walk", walk, &fixture.walk_clip());
        fixture.add_object("run", run, &fixture.run_clip());
        fixture.add_object("map", map, &fixture.retarget_map());
        fixture.write(&fixture.source());
        fixture
    }

    fn key() -> AssetKey {
        AssetKey::project("assets/locomotion.acaciadata").unwrap()
    }

    fn add_object<T: Asset + serde::Serialize>(&mut self, name: &str, id: AssetId, asset: &T) {
        let path = self.root.join(format!("{name}-object"));
        fs::write(&path, asset_codec::encode(asset).unwrap()).unwrap();
        self.objects.insert(id, path);
        let key = AssetKey::project(format!("assets/{name}.acaciadata")).unwrap();
        self.project.insert(key, id);
    }

    fn walk_clip(&self) -> AnimationClip3D {
        let mut clip = clip(self.target, 1.0, Vec3::X, LoopMode::Loop);
        clip.root_motion = Some(RootMotionTrack {
            translations: curve(Vec3::ZERO, Vec3::Z, 1.0),
            rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        });
        clip
    }

    fn run_clip(&self) -> AnimationClip3D {
        clip(self.from, 0.5, Vec3::Z * 0.5, LoopMode::Once)
    }

    fn retarget_map(&self) -> RetargetMap {
        RetargetMapDescriptor {
            source_skeleton: self.from,
            target_skeleton: self.target,
            mappings: [
                (vec!["root"], RetargetTranslation::ScaledDelta),
                (vec!["root", "foot"], RetargetTranslation::RestPose),
            ]
            .into_iter()
            .map(|(path, translation)| RetargetBoneMapping {
                source: BonePath::new(path.clone()),
                target: BonePath::new(path),
                optional: false,
                translation,
                relative_scale: false,
            })
            .collect(),
            chains: Vec::new(),
            unmapped_bones: UnmappedBonePolicy::Reject,
            rest_alignment: Quat::IDENTITY,
            translation_scale: 1.0,
            root_motion: None,
        }
        .compile(&skeleton(0.5), &skeleton(1.0))
        .unwrap()
    }

    fn source(&self) -> MotionDatabaseSource {
        let retarget = MotionDatabaseRetarget {
            map: self.map,
            source_skeleton: self.from,
        };
        MotionDatabaseSource::new(
            self.target,
            config(&["foot"]),
            vec![
                MotionDatabaseClip {
                    clip_id: self.walk,
                    retarget: None,
                },
                MotionDatabaseClip {
                    clip_id: self.run,
                    retarget: Some(retarget),
                },
            ],
        )
    }

    fn write(&self, source: &MotionDatabaseSource) {
        fs::write(&self.path, toml::to_string(source).unwrap()).unwrap();
    }

    fn analyze(&self) -> Result<ImportAnalysis, AssetRegistryError> {
        let request = ImportAnalyzeRequest::new(
            self.database,
            Self::key(),
            self.path.clone(),
            self.root.to_string_lossy().into_owned(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            self.project.clone(),
        )
        .unwrap();
        AcaciaDataImporter::default().analyze(&request)
    }

    /// An execute request pinning the objects of `declared` only.
    fn request(&self, declared: &[AssetId], action_variant: &str) -> ImportExecuteRequest {
        let identity = ImportActionIdentity::new(
            ImportPrimaryInput::new(
                self.database,
                Self::key(),
                hash_file(Path::new(&self.path)).unwrap(),
            )
            .unwrap(),
            Vec::new(),
            declared
                .iter()
                .map(|id| {
                    let digest = hash_file(&self.objects[id]).unwrap();
                    ImportAssetDependency::new(*id, Some(digest), vec![id.to_string()]).unwrap()
                })
                .collect(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            ImporterActionIdentity::new(
                "acaciadata",
                ACACIADATA_IMPORTER_ALGORITHM,
                action_variant,
                "acacia-import",
                "test",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        ImportExecuteRequest::new(
            identity,
            self.path.clone(),
            self.root.join("output").to_string_lossy().into_owned(),
            self.root.to_string_lossy().into_owned(),
        )
        .unwrap()
        .with_dependency_objects(
            declared
                .iter()
                .map(|id| (*id, self.objects[id].clone()))
                .collect(),
        )
        .unwrap()
    }

    fn import(&self) -> Result<(ImportExecuteRequest, ImportResult), AssetRegistryError> {
        let analysis = self.analyze()?;
        let request = self.request(analysis.asset_dependencies(), analysis.action_variant());
        let result = AcaciaDataImporter::default().execute(&request, &mut ())?;
        Ok((request, result))
    }

    fn import_error(&self) -> String {
        match self.import() {
            Ok(_) => panic!("the import must fail"),
            Err(error) => error.to_string(),
        }
    }

    fn assets(&self) -> HashSet<AssetId> {
        HashSet::from([self.target, self.from, self.walk, self.run, self.map])
    }
}

#[test]
fn imported_database_equals_a_direct_build_of_the_same_assets() {
    let fixture = Fixture::new();
    let (request, result) = fixture.import().unwrap();
    request.validate_result(&result).unwrap();
    let [output] = &result.outputs[..] else {
        panic!("one output expected, got {:?}", result.outputs);
    };
    assert_eq!(output.type_name, MotionDatabase::TYPE_NAME);
    assert_eq!(
        output.dependencies.iter().copied().collect::<HashSet<_>>(),
        fixture.assets()
    );
    let mut context = LoadContext::new(fixture.database);
    let imported = MotionDatabaseLoader
        .load(&fs::read(&output.output_path).unwrap(), &mut context)
        .unwrap();
    assert_eq!(
        context.dependencies.into_iter().collect::<HashSet<_>>(),
        HashSet::from([fixture.target, fixture.walk, fixture.run, fixture.map])
    );

    let walk = LoadedClipSource::from_assets(Arc::new(fixture.walk_clip()), fixture.target, None);
    let run = LoadedClipSource::from_assets(
        Arc::new(fixture.run_clip()),
        fixture.target,
        Some((Arc::new(fixture.retarget_map()), Arc::new(skeleton(0.5)))),
    );
    let clips = [
        (ClipSource::from(fixture.walk), walk.unwrap()),
        (
            ClipSource::retargeted(fixture.run, fixture.map),
            run.unwrap(),
        ),
    ];
    let direct =
        build_database(fixture.target, &skeleton(1.0), &clips, &config(&["foot"])).unwrap();
    assert_eq!(imported, direct);
    assert_eq!(imported.frame_count, 15);

    // The run clip's frame at 0.3 s, retargeted onto the database skeleton.
    let frame = 13;
    let query = direct.frame(frame).unwrap();
    let matched = query_database(
        &imported,
        query,
        0,
        &MotionMatchConfig {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 1,
            inertialize_duration: 0.0,
            change_threshold: 0.0,
            async_queries: false,
            desired_velocity_param: None,
            desired_facing_param: None,
            steering_half_life: DEFAULT_STEERING_HALF_LIFE,
        },
    )
    .unwrap();
    assert_eq!(
        (matched.clip_index, matched.time, matched.cost),
        (1, direct.clip_times[frame], 0.0)
    );
}

#[test]
fn authoring_errors_name_the_source_and_the_problem() {
    let fixture = Fixture::new();
    let path = &fixture.path;

    let mut source = fixture.source();
    source.config = config(&["absent"]);
    fixture.write(&source);
    let error = fixture.import_error();
    assert!(
        error.contains(&format!(
            "{path}: pose bone 'absent' is not in the skeleton"
        )),
        "{error}"
    );

    let mut source = fixture.source();
    source.clips[1].retarget = None;
    fixture.write(&source);
    let error = fixture.import_error();
    assert!(
        error.contains(&format!(
            "{path}: clip {}: clip skeleton {}",
            fixture.run, fixture.from
        )) && error.contains("assign an explicit retarget map"),
        "{error}"
    );

    let mut source = fixture.source();
    if let Some(retarget) = &mut source.clips[1].retarget {
        retarget.source_skeleton = fixture.target;
    }
    fixture.write(&source);
    let error = fixture.import_error();
    assert!(
        error.contains(&format!(
            "{path}: retarget map {} converts from skeleton {}",
            fixture.map, fixture.from
        )),
        "{error}"
    );

    let text = toml::to_string(&fixture.source()).unwrap();
    fs::write(
        path,
        text.replace("motion_database.v1", "motion_database.v0"),
    )
    .unwrap();
    let error = fixture.import_error();
    assert!(
        error.contains(&format!("{path}: authored source must declare"))
            && error.contains("schema = \"acacia.motion_database.v1\""),
        "{error}"
    );
}

#[test]
fn missing_or_undeclared_dependencies_fail_the_import() {
    let mut fixture = Fixture::new();
    let map = fixture.map;
    fixture.project.retain(|_, id| *id != map);
    let error = fixture.import_error();
    assert!(
        error.contains(&format!(
            "{}: import analysis could not resolve",
            fixture.path
        )) && error.contains(&map.to_string()),
        "{error}"
    );

    let fixture = Fixture::new();
    let analysis = fixture.analyze().unwrap();
    assert!(
        analysis
            .action_variant()
            .ends_with(&format!("{MOTION_DATABASE_ACTION}-v{BUILDER_VERSION}"))
    );
    let declared = analysis.asset_dependencies();
    assert_eq!(
        declared.iter().copied().collect::<HashSet<_>>(),
        fixture.assets()
    );
    // Execute reads every declared asset: without any one of them it fails.
    for omitted in declared {
        let rest: Vec<_> = declared
            .iter()
            .copied()
            .filter(|id| id != omitted)
            .collect();
        let request = fixture.request(&rest, analysis.action_variant());
        let error = match AcaciaDataImporter::default().execute(&request, &mut ()) {
            Ok(_) => panic!("an undeclared {omitted} must fail the import"),
            Err(error) => error.to_string(),
        };
        let expected = format!(
            "{} dependency {omitted}: was not declared by import analysis",
            fixture.path
        );
        assert!(error.contains(&expected), "{error}");
    }
}

#[test]
fn streamed_clips_are_rejected() {
    let fixture = Fixture::new();
    let segmented = fixture
        .walk_clip()
        .segmented(fixture.walk, "", 0.5)
        .unwrap()
        .clip;
    fs::write(
        &fixture.objects[&fixture.walk],
        asset_codec::encode(&segmented).unwrap(),
    )
    .unwrap();
    let error = fixture.import_error();
    assert!(
        error.contains(&format!(
            "{}: clip {} streams its curves in segments",
            fixture.path, fixture.walk
        )),
        "{error}"
    );
}

#[test]
fn motion_database_import_requires_the_animation_package() {
    let fixture = Fixture::new();
    let (request, _) = fixture.import().unwrap();
    let error = match AcaciaDataImporter::for_packages(false, false, false, false)
        .execute(&request, &mut ())
    {
        Ok(_) => panic!("the import must require acacia-animation3d"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("acacia-animation3d"), "{error}");
}
