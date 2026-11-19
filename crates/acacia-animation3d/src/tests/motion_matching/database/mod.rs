use super::*;
use crate::motion_matching::features::FeatureWeights;
use crate::skeleton::{BoneTransform, Skeleton};
use acacia_loader::{AssetServer, HandleState};
use glam::{Mat4, Vec2, Vec3};

fn schema() -> MotionFeatureSchema {
    let skeleton = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    MotionFeatureSchema::new(
        AssetId::NIL,
        &skeleton,
        vec![0],
        vec![0.5],
        FeatureWeights::default(),
    )
    .unwrap()
}

fn one_frame() -> MotionDatabase {
    let mut db = MotionDatabase::new(schema(), 30.0);
    db.clips = vec![AssetId::new().into()];
    db.features = vec![0.0; db.schema.dimension()];
    db.clip_indices = vec![0];
    db.clip_times = vec![0.0];
    db.tags = vec![0];
    db.frame_count = 1;
    db
}

/// The error the loader reports for `bytes`.
fn load_error(bytes: &[u8]) -> String {
    let mut server = AssetServer::new();
    server.register_loader(MotionDatabaseLoader);
    let handle = server.load_from_bytes::<MotionDatabase>(AssetId::new(), bytes);
    assert_eq!(handle.state(), HandleState::Failed);
    handle.error().unwrap().to_string()
}

#[test]
fn test_empty_database() {
    let db = MotionDatabase::new(schema(), 30.0);
    assert_eq!(db.frame_count, 0);
    assert!(db.clips.is_empty());
    assert!(db.features.is_empty());
    assert_eq!(db.frame(0), None);
    assert_eq!(db.sample_rate, 30.0);
}

#[test]
fn test_tag_bit_lookup() {
    let mut db = MotionDatabase::new(schema(), 30.0);
    db.tag_names.push("idle".to_string());
    db.tag_names.push("walk".to_string());
    db.tag_names.push("run".to_string());

    assert_eq!(db.tag_bit("idle"), Some(0));
    assert_eq!(db.tag_bit("walk"), Some(1));
    assert_eq!(db.tag_bit("run"), Some(2));
    assert_eq!(db.tag_bit("jump"), None);
}

#[test]
fn baked_databases_round_trip_with_their_schema() {
    let db = one_frame();
    let decoded = MotionDatabase::decode(&crate::asset_codec::encode(&db).unwrap()).unwrap();
    assert_eq!(decoded.schema, db.schema);
    assert_eq!(decoded.features, db.features);
    assert_eq!(decoded.frame(0).map(<[f32]>::len), Some(10));
}

#[test]
fn inconsistent_databases_are_rejected_at_load() {
    type Mutation = fn(&mut MotionDatabase);
    let mutations: [(Mutation, &str); 6] = [
        (
            |db| db.clip_times.push(1.0),
            "per-frame arrays do not match the frame count",
        ),
        (
            |db| {
                db.features.pop();
            },
            "feature count does not match the frame count and schema dimension",
        ),
        (
            |db| db.schema.mean.push(0.0),
            "feature normalization does not match the schema",
        ),
        (
            |db| db.schema.weights.pose_velocities = f32::NAN,
            "feature weights must be finite and non-negative",
        ),
        (
            |db| db.features[3] = f32::INFINITY,
            "sample rate, frame times and features must be finite",
        ),
        (
            |db| db.clip_indices[0] = 1,
            "a frame references a missing clip",
        ),
    ];
    for (mutate, reason) in mutations {
        let mut db = one_frame();
        mutate(&mut db);
        let error = load_error(&crate::asset_codec::encode(&db).unwrap());
        assert!(
            error.contains(&format!("invalid {}: {reason}", MotionDatabase::TYPE_NAME)),
            "{error}"
        );
    }
}

/// The database layout before feature schemas: fixed six-bone pose and
/// four-sample trajectory features per frame.
#[derive(Serialize)]
struct UnversionedDatabase {
    skeleton_id: AssetId,
    clips: Vec<ClipSource>,
    pose_features: Vec<([Vec3; 6], [Vec3; 6])>,
    trajectory_features: Vec<([Vec2; 4], [Vec2; 4])>,
    clip_indices: Vec<u16>,
    clip_times: Vec<f32>,
    tags: Vec<TagMask>,
    tag_names: Vec<String>,
    sample_rate: f32,
    frame_count: u32,
}

#[test]
fn old_layouts_and_versions_ask_for_a_rebake() {
    let old = UnversionedDatabase {
        skeleton_id: AssetId::new(),
        clips: vec![AssetId::new().into()],
        pose_features: vec![([Vec3::ONE; 6], [Vec3::ZERO; 6])],
        trajectory_features: vec![([Vec2::ZERO; 4], [Vec2::X; 4])],
        clip_indices: vec![0],
        clip_times: vec![0.0],
        tags: vec![0],
        tag_names: Vec::new(),
        sample_rate: 30.0,
        frame_count: 1,
    };
    let mut newer = one_frame();
    newer.format_version = FORMAT_VERSION + 1;
    for bytes in [
        acacia_binary::typed_payload::encode(MotionDatabase::TYPE_NAME, &old).unwrap(),
        crate::asset_codec::encode(&newer).unwrap(),
    ] {
        let error = load_error(&bytes);
        assert!(
            error.contains(MotionDatabase::TYPE_NAME)
                && error.contains("re-bake the motion database"),
            "{error}"
        );
    }
    assert!(
        load_error(&crate::asset_codec::encode(&newer).unwrap()).contains(&format!(
            "format version {}, expected {FORMAT_VERSION}",
            FORMAT_VERSION + 1
        ))
    );
}
