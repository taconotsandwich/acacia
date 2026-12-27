use std::collections::BTreeMap;

use acacia_animation2d::skeleton::{ResolvedAttachment2D, decode_skin_2d};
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
        Skin2DImporter.analyze(request, source)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = std::fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        Skin2DImporter.execute(ctx, source)
    }
}

fn run_import(
    toml_text: &str,
    extra_assets: &[(&str, AssetId)],
) -> Result<(ImportResult, tempfile::TempDir), AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let source = root.join("knight.acaciadata");
    std::fs::write(&source, toml_text).unwrap();
    let id = AssetId::new();
    let key = AssetKey::project("assets/knight.acaciadata").unwrap();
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
fn round_trips_skin_with_skeleton_and_attachment_sprites() {
    let skeleton_id = AssetId::new();
    let sprite_id = AssetId::new();
    let seq_frame_id = AssetId::new();
    let skeleton_ref = "project://assets/hero.acaciadata";
    let sprite_ref = "project://assets/shield.png";
    let seq_ref = "project://assets/shield_glow.png";

    let toml_text = format!(
        r#"
type = "acacia.animation2d.skin2d"
schema = "acacia.skin_2d"
name = "knight_armor"
skeleton = "{skeleton_ref}"
bones = [1, 2]
ik_constraints = [0]

[[entries]]
slot = 0
name = "shield"
[entries.attachment]
kind = "region"
sprite = "{sprite_ref}"
offset = [0.25, -0.5]
rotation = 0.5
size = [1.0, 1.2]
sequence_frames = ["{seq_ref}"]

[[entries]]
slot = 1
name = "muzzle"
[entries.attachment]
kind = "point"
position = [2.0, 0.0]
rotation = 1.57
"#
    );

    let (result, _dir) = run_import(
        &toml_text,
        &[
            (skeleton_ref, skeleton_id),
            (sprite_ref, sprite_id),
            (seq_ref, seq_frame_id),
        ],
    )
    .expect("valid skin must import");
    let bytes = std::fs::read(&result.outputs[0].output_path).unwrap();
    let decoded = decode_skin_2d(&bytes).expect("Skin2DLoader codec must decode output");
    let stored: StoredSkin2D =
        acacia_binary::typed_payload::decode(Skin2D::TYPE_NAME, &bytes).expect("stored Skin2D payload");
    assert_eq!(acacia_animation2d::engine::skin_name(&decoded), "knight_armor");
    assert_eq!(acacia_animation2d::engine::skin_skeleton_id(&decoded), skeleton_id);
    assert_eq!(stored.bones, &[1, 2]);
    assert_eq!(stored.ik_constraints, &[0]);
    assert!(acacia_animation2d::engine::skin_sprite_dependencies(&decoded).contains(&sprite_id));
    assert!(acacia_animation2d::engine::skin_sprite_dependencies(&decoded).contains(&seq_frame_id));
    let entries = acacia_animation2d::engine::skin_entries(&decoded);
    let Some(ResolvedAttachment2D::Region { sequence_frames, .. }) = entries
        .iter()
        .find(|e| e.key.slot == 0 && e.key.name == "shield")
        .map(|e| &e.attachment)
    else {
        panic!("expected region attachment");
    };
    assert_eq!(sequence_frames.len(), 1);
    assert!(matches!(
        entries
            .iter()
            .find(|e| e.key.slot == 1 && e.key.name == "muzzle")
            .map(|e| &e.attachment),
        Some(ResolvedAttachment2D::Point(_))
    ));
}

#[test]
fn rejects_bad_references_schema_and_duplicate_entries() {
    let bad_skeleton = r#"
type = "acacia.animation2d.skin2d"
schema = "acacia.skin_2d"
skeleton = "project://assets/missing_skel.acaciadata"
"#;
    assert_eq!(
        run_import(bad_skeleton, &[]).unwrap_err().import_field(),
        Some("skeleton")
    );

    let bad_schema = r#"
type = "acacia.animation2d.skin2d"
schema = "wrong.skin"
"#;
    assert_eq!(run_import(bad_schema, &[]).unwrap_err().import_field(), Some("schema"));

    let sprite_id = AssetId::new();
    let sprite_ref = "project://assets/a.png";
    let dup_entries = format!(
        r#"
type = "acacia.animation2d.skin2d"
schema = "acacia.skin_2d"
[[entries]]
slot = 0
name = "dup"
[entries.attachment]
kind = "region"
sprite = "{sprite_ref}"
size = [1.0, 1.0]
[[entries]]
slot = 0
name = "dup"
[entries.attachment]
kind = "region"
sprite = "{sprite_ref}"
size = [1.0, 1.0]
"#
    );
    assert_eq!(
        run_import(&dup_entries, &[(sprite_ref, sprite_id)])
            .unwrap_err()
            .import_field(),
        Some("entries[1].name")
    );

    let bad_seq = format!(
        r#"
type = "acacia.animation2d.skin2d"
schema = "acacia.skin_2d"
[[entries]]
slot = 0
name = "s"
[entries.attachment]
kind = "region"
sprite = "{sprite_ref}"
size = [1.0, 1.0]
sequence_frames = ["project://assets/missing_seq.png"]
"#
    );
    assert_eq!(
        run_import(&bad_seq, &[(sprite_ref, sprite_id)])
            .unwrap_err()
            .import_field(),
        Some("entries[0].attachment.sequence_frames[0]")
    );
}
