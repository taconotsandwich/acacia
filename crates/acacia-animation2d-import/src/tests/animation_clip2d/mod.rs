use std::collections::BTreeMap;

use acacia_animation2d::tracks::{Timeline2D, decode_animation_clip_2d};
use acacia_asset::{
    AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportTarget, Importer, ImporterMetadata, ImporterSettings, ImporterSettingsSchema,
};
use acacia_core::AssetId;
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;

use super::*;

struct Harness;

impl Importer for Harness {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "acaciadata",
            "test-alg",
            "acacia-core",
            ["acaciadata"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let text = std::fs::read_to_string(request.source_path())?;
        let source = AcaciaDataSource::parse(request.source_path(), &text)?;
        AnimationClip2DImporter.analyze(request, source)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = std::fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        AnimationClip2DImporter.execute(ctx, source)
    }
}

fn run_import(
    toml_text: &str,
    extra_assets: &[(&str, AssetId)],
) -> Result<(ImportResult, tempfile::TempDir), AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("walk.acaciadata");
    std::fs::write(&source, toml_text).unwrap();
    let id = AssetId::new();
    let key = AssetKey::project("assets/walk.acaciadata").unwrap();
    let mut map = BTreeMap::from([(key.clone(), id)]);
    for (asset_key, asset_id) in extra_assets {
        map.insert(AssetKey::parse(*asset_key).unwrap(), *asset_id);
    }
    let analyze_req = ImportAnalyzeRequest::new(
        id,
        key,
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        map,
    )
    .unwrap();
    let analysis = Harness.analyze(&analyze_req)?;
    let out_dir = root.join("cache");
    let exec_req = acacia_import_test_support::test_execute_request(&Harness, &analyze_req, &analysis, &out_dir);
    let result = Harness.execute(&exec_req, &mut ())?;
    exec_req.validate_result(&result).unwrap();
    Ok((result, dir))
}

#[test]
fn round_trips_clip_with_bezier_deform_constraints_and_tags() {
    let skel_id = AssetId::new();
    let skel_ref = "project://assets/hero.acaciadata";
    let toml_text = format!(
        r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
name = "walk"
skeleton = "{skel_ref}"
duration = 1.0

[[timelines]]
kind = "bone_rotate"
bone = 0
[[timelines.keys]]
time = 0.0
values = [0.0]
curve = [0.25, 0.1, 0.75, 0.9]
[[timelines.keys]]
time = 1.0
values = [1.5]

[[timelines]]
kind = "slot_rgba"
slot = 0
[[timelines.keys]]
time = 0.0
values = [1.0, 1.0, 1.0, 1.0]
curve = "stepped"
[[timelines.keys]]
time = 0.5
values = [0.5, 0.5, 0.5, 0.8]

[[timelines]]
kind = "deform"
slot = 0
attachment = "cape"
vertex_count = 4
[[timelines.keys]]
time = 0.0
offset = 1
deltas = [[0.1, -0.2], [0.0, 0.3]]
curve = "linear"

[[timelines]]
kind = "ik_constraint"
constraint = 0
[[timelines.keys]]
time = 0.0
mix = 1.0
softness = 0.05
bend_direction = -1
compress = true

[[timelines]]
kind = "physics_constraint_reset"
times = [0.0, 0.5]

[[tags]]
name = "footstep"
start_time = 0.25
end_time = 0.25
"#
    );

    let (result, _dir) = run_import(&toml_text, &[(skel_ref, skel_id)]).expect("valid clip must import");
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_animation_clip_2d(&bytes).expect("AnimationClip2DLoader codec must decode output");
    let stored: StoredAnimationClip2D =
        acacia_binary::typed_payload::decode(AnimationClip2D::TYPE_NAME, &bytes).expect("stored clip payload");
    assert_eq!(acacia_animation2d::engine::clip_2d_name(&decoded), "walk");
    assert_eq!(acacia_animation2d::engine::clip_2d_skeleton_id(&decoded), skel_id);
    assert!((acacia_animation2d::engine::clip_2d_duration(&decoded) - 1.0).abs() < 1e-6);
    assert_eq!(stored.timelines.len(), 5);
    assert!(matches!(stored.timelines[0], Timeline2D::BoneRotate { bone: 0, .. }));
    assert!(matches!(stored.timelines[2], Timeline2D::Deform(_)));
    assert_eq!(stored.tags.len(), 1);
    assert_eq!(stored.tags[0].name, "footstep");
}

#[test]
fn rejects_non_monotonic_bezier_deform_and_tag_errors_by_field() {
    let cases = [
        (
            "duration",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = -0.1
"#,
        ),
        (
            "timelines[0].keys[1].time",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = 1.0
[[timelines]]
kind = "bone_rotate"
bone = 0
[[timelines.keys]]
time = 0.5
values = [0.0]
[[timelines.keys]]
time = 0.5
values = [1.0]
"#,
        ),
        (
            "timelines[0].keys[0].curve",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = 1.0
[[timelines]]
kind = "bone_rotate"
bone = 0
[[timelines.keys]]
time = 0.2
values = [0.0]
curve = [0.1, 0.0, 0.5, 1.0]
[[timelines.keys]]
time = 0.8
values = [1.0]
"#,
        ),
        (
            "timelines[0].keys[0].deltas",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = 1.0
[[timelines]]
kind = "deform"
slot = 0
attachment = "cape"
vertex_count = 2
[[timelines.keys]]
time = 0.0
offset = 1
deltas = [[0.1, 0.0], [0.2, 0.0]]
"#,
        ),
        (
            "timelines[0].keys[0].values[0]",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = 1.0
[[timelines]]
kind = "slot_alpha"
slot = 0
[[timelines.keys]]
time = 0.0
values = [1.5]
"#,
        ),
        (
            "tags[0].end_time",
            r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
duration = 1.0
[[tags]]
name = "bad_range"
start_time = 0.6
end_time = 0.4
"#,
        ),
    ];

    for (expected_field, toml_text) in cases {
        let err = run_import(toml_text, &[]).expect_err(expected_field);
        assert_eq!(err.import_field(), Some(expected_field), "{err}");
    }
}

#[test]
fn imports_physics_constraint_mass_channel_timeline() {
    use acacia_animation2d::tracks::PhysicsChannel2D;

    let toml_text = r#"
type = "acacia.animation2d.animationclip2d"
schema = "acacia.animation_clip_2d"
name = "mass_curve"
duration = 0.5

[[timelines]]
kind = "physics_constraint"
constraint = 0
channel = "Mass"
[[timelines.keys]]
time = 0.0
values = [0.23]
"#;
    let (result, _dir) = run_import(toml_text, &[]).expect("Mass physics channel must import");
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let stored: StoredAnimationClip2D =
        acacia_binary::typed_payload::decode(AnimationClip2D::TYPE_NAME, &bytes).unwrap();
    assert!(matches!(
        stored.timelines.as_slice(),
        [Timeline2D::PhysicsConstraint {
            constraint: Some(0),
            channel: PhysicsChannel2D::Mass,
            ..
        }]
    ));
}
