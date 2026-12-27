use std::collections::BTreeMap;

use acacia_animation2d::skeleton::{
    BoneInheritMode, PathPositionMode, PathRotateMode, PathSpacingMode, SlotBlendMode, decode_skeleton_2d,
};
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
        Skeleton2DImporter.analyze(request, source)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = std::fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        Skeleton2DImporter.execute(ctx, source)
    }
}

fn run_import(
    toml_text: &str,
    extra_assets: &[(&str, AssetId)],
) -> Result<(ImportResult, tempfile::TempDir), AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("hero.acaciadata");
    std::fs::write(&source, toml_text).unwrap();
    let id = AssetId::new();
    let key = AssetKey::project("assets/hero.acaciadata").unwrap();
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
fn round_trips_full_skeleton_with_constraints_and_default_skin() {
    let sprite_id = AssetId::new();
    let skin_id = AssetId::new();
    let clip_id = AssetId::new();
    let sprite_ref = "project://assets/hero.png";
    let skin_ref = "project://assets/armor.acaciadata";
    let clip_ref = "project://assets/run.acaciadata";

    let toml_text = format!(
        r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
name = "hero"

[[bones]]
name = "root"
length = 0.0

[[bones]]
name = "upper_arm"
parent = 0
length = 1.5
inherit = "no_scale"
[bones.setup]
position = [0.0, 2.0]
rotation = 0.25
scale = [1.0, 1.0]
shear = [0.0, 0.0]

[[bones]]
name = "forearm"
parent = 1
length = 1.2

[[bones]]
name = "ik_target"
parent = 0
length = 0.0

[[slots]]
name = "arm_slot"
bone = 1
attachment = "arm_region"
color = [1.0, 0.9, 0.8, 1.0]
blend_mode = "Additive"

[[slots]]
name = "path_slot"
bone = 0
attachment = "spine_path"

[[ik_constraints]]
name = "arm_ik"
order = 0
bones = [1, 2]
target = 3
bend_direction = -1
softness = 0.1
mix = 0.8

[[transform_constraints]]
name = "follow_root"
order = 1
bones = [3]
target = 0
mix_rotate = 0.5
mix_x = 1.0
mix_y = 1.0

[[path_constraints]]
name = "arm_path"
order = 2
bones = [1, 2]
target_slot = 1
position_mode = "percent"
spacing_mode = "length"
rotate_mode = "tangent"

[[physics_constraints]]
name = "arm_spring"
order = 3
bone = 2
inertia = 0.8
strength = 90.0
damping = 0.9
limit = 100.0
rotate = 1.0

[[default_skin.entries]]
slot = 0
name = "arm_region"
[default_skin.entries.attachment]
kind = "region"
sprite = "{sprite_ref}"
size = [1.5, 0.5]

[[default_skin.entries]]
slot = 1
name = "spine_path"
[default_skin.entries.attachment]
kind = "path"
lengths = [2.0]
closed = false
[default_skin.entries.attachment.vertices]
kind = "local"
points = [[-0.5, 0.0], [0.0, 0.0], [0.5, 0.0], [1.5, 0.0], [2.0, 0.0], [2.5, 0.0]]

[[named_skins]]
name = "armor"
asset = "{skin_ref}"

[[named_clips]]
name = "run"
asset = "{clip_ref}"
"#
    );

    let (result, _dir) = run_import(
        &toml_text,
        &[(sprite_ref, sprite_id), (skin_ref, skin_id), (clip_ref, clip_id)],
    )
    .expect("valid skeleton must import");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, Skeleton2D::TYPE_NAME);

    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_skeleton_2d(&bytes).expect("Skeleton2DLoader codec must decode output");
    let stored: StoredSkeleton2D =
        acacia_binary::typed_payload::decode(Skeleton2D::TYPE_NAME, &bytes).expect("stored Skeleton2D payload");
    assert_eq!(acacia_animation2d::engine::skeleton_name(&decoded), "hero");
    assert_eq!(acacia_animation2d::engine::skeleton_bones(&decoded).len(), 4);
    assert_eq!(
        acacia_animation2d::engine::skeleton_bones(&decoded)[1].inherit,
        BoneInheritMode::NoScale
    );
    assert_eq!(acacia_animation2d::engine::skeleton_slots(&decoded).len(), 2);
    assert_eq!(
        acacia_animation2d::engine::skeleton_slots(&decoded)[0].blend_mode,
        SlotBlendMode::Additive
    );
    assert_eq!(stored.ik_constraints.len(), 1);
    assert_eq!(stored.transform_constraints.len(), 1);
    assert_eq!(stored.path_constraints.len(), 1);
    assert_eq!(stored.path_constraints[0].position_mode, PathPositionMode::Percent);
    assert_eq!(stored.path_constraints[0].spacing_mode, PathSpacingMode::Length);
    assert_eq!(stored.path_constraints[0].rotate_mode, PathRotateMode::Tangent);
    assert_eq!(stored.physics_constraints.len(), 1);
    assert_eq!(
        acacia_animation2d::engine::skeleton_named_skin(&decoded, "armor"),
        Some(skin_id)
    );
    assert_eq!(
        acacia_animation2d::engine::skeleton_named_clip(&decoded, "run"),
        Some(clip_id)
    );
    assert!(
        acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&decoded))
            .iter()
            .any(|e| e.key.slot == 0 && e.key.name == "arm_region")
    );
    assert!(acacia_animation2d::engine::skeleton_sprite_dependencies(&decoded).contains(&sprite_id));
}

#[test]
fn rejects_invalid_fields_with_exact_field_paths() {
    let cases = [
        (
            "schema",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "wrong.schema"
[[bones]]
name = "root"
"#,
        ),
        (
            "version",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
version = 1
[[bones]]
name = "root"
"#,
        ),
        (
            "bones",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
bones = []
"#,
        ),
        (
            "bones[0].parent",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
parent = 0
"#,
        ),
        (
            "bones[1].length",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[bones]]
name = "arm"
parent = 0
length = -1.0
"#,
        ),
        (
            "slots[0].bone",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[slots]]
name = "s"
bone = 3
"#,
        ),
        (
            "ik_constraints[0].bend_direction",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[bones]]
name = "target"
parent = 0
[[ik_constraints]]
name = "bad_ik"
bones = [0]
target = 1
bend_direction = 0
"#,
        ),
        (
            "default_skin.entries[0].attachment.sprite",
            r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[slots]]
name = "body"
bone = 0
[[default_skin.entries]]
slot = 0
name = "torso"
[default_skin.entries.attachment]
kind = "region"
sprite = "project://assets/missing.png"
size = [1.0, 1.0]
"#,
        ),
    ];

    for (expected_field, toml_text) in cases {
        let err = run_import(toml_text, &[]).expect_err(expected_field);
        assert_eq!(err.import_field(), Some(expected_field), "{err}");
    }
}

#[test]
fn rejects_non_parent_child_two_bone_ik_and_duplicate_constraint_names() {
    let non_chain = r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[bones]]
name = "left"
parent = 0
[[bones]]
name = "right"
parent = 0
[[ik_constraints]]
name = "bad_chain"
bones = [1, 2]
target = 0
"#;
    let err = run_import(non_chain, &[]).unwrap_err();
    assert_eq!(err.import_field(), Some("ik_constraints[0].bones"));

    let dup_constraint = r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[bones]]
name = "target"
parent = 0
[[ik_constraints]]
name = "shared"
bones = [0]
target = 1
[[transform_constraints]]
name = "shared"
bones = [0]
target = 1
"#;
    let err = run_import(dup_constraint, &[]).unwrap_err();
    assert_eq!(err.import_field(), Some("transform_constraints[0].name"));
}

#[test]
fn ensures_weighted_vertices_sort_bind_positions_in_lockstep_with_influences() {
    let sprite_id = AssetId::new();
    let sprite_ref = "project://assets/mesh.png";
    let toml_text = format!(
        r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
[[bones]]
name = "root"
[[bones]]
name = "tip"
parent = 0
[[slots]]
name = "s"
bone = 0
[[default_skin.entries]]
slot = 0
name = "body_mesh"
[default_skin.entries.attachment]
kind = "mesh"
sprite = "{sprite_ref}"
uvs = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]
indices = [0, 1, 2]
hull_vertex_count = 3
[default_skin.entries.attachment.vertices]
kind = "weighted"
vertices = [
    [{{ bone = 0, position = [1.0, 2.0], weight = 0.25 }}, {{ bone = 1, position = [9.0, 8.0], weight = 0.75 }}],
    [{{ bone = 0, position = [3.0, 4.0], weight = 1.0 }}],
    [{{ bone = 1, position = [5.0, 6.0], weight = 1.0 }}],
]
"#
    );
    let (result, _dir) = run_import(&toml_text, &[(sprite_ref, sprite_id)]).unwrap();
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_skeleton_2d(&bytes).unwrap();
    let att = &acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&decoded))
        .iter()
        .find(|e| e.key.slot == 0 && e.key.name == "body_mesh")
        .unwrap()
        .attachment;
    let acacia_animation2d::skeleton::ResolvedAttachment2D::Mesh { vertices, .. } = att else {
        panic!("expected mesh attachment");
    };
    let acacia_animation2d::skeleton::VertexVertices2D::Weighted {
        influences,
        bind_positions,
    } = vertices
    else {
        panic!("expected weighted vertices");
    };
    let v0 = influences.vertex(0).unwrap();
    assert_eq!(v0[0].joint, 1);
    assert_eq!(v0[1].joint, 0);
    assert_eq!(bind_positions[0], glam::Vec2::new(9.0, 8.0));
    assert_eq!(bind_positions[1], glam::Vec2::new(1.0, 2.0));
}

#[test]
fn omitted_bone_setup_defaults_scale_to_one() {
    let toml_text = r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
name = "minimal"

[[bones]]
name = "root"
length = 10.0

[[bones]]
name = "child"
parent = 0
length = 8.0
"#;
    let (result, _dir) = run_import(toml_text, &[]).unwrap();
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_skeleton_2d(&bytes).unwrap();
    for bone in acacia_animation2d::engine::skeleton_bones(&decoded) {
        assert_eq!(bone.setup.trs.scale, glam::Vec2::ONE);
    }
}
