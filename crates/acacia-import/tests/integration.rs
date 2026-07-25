use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, AssetKey, AssetRegistry, ImportManifest, ImportRecord, ImportRole, ImportTarget,
    ManifestOutput,
};
use acacia_core::AssetId;
use acacia_import::{CopyImporter, ImportPipeline, ImporterRegistry};

// Generate a unique temp directory path using a random AssetId.
fn make_temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir()
        .join(format!("acacia-integ-{}-{}", label, id))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir.canonicalize().expect("canonical temp dir")
}

fn test_pipeline(asset_dir: &Path) -> ImportPipeline {
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(CopyImporter, acacia_asset::ImporterImplementation::BuiltIn)
        .expect("register copy importer");
    registry.into_pipeline_with_target(
        asset_dir
            .parent()
            .expect("asset directory has project root"),
        target,
    )
}

fn import_record<'a>(pipeline: &'a ImportPipeline, source_path: &str) -> &'a ImportRecord {
    let source_key = AssetKey::project(source_path).expect("canonical project source key");
    pipeline
        .manifest()
        .get(&source_key)
        .unwrap_or_else(|| panic!("manifest record for {source_path}"))
}

fn primary_output(record: &ImportRecord, asset_id: AssetId) -> &ManifestOutput {
    record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id && output.subasset.is_none())
        .unwrap_or_else(|| panic!("primary manifest output for {asset_id}"))
}

fn resolved_output_path(pipeline: &ImportPipeline, asset_id: AssetId) -> PathBuf {
    pipeline
        .output_path(asset_id)
        .expect("resolve import output")
        .expect("import output exists")
}

include!("integration/importing.rs");
include!("integration/lifecycle.rs");
