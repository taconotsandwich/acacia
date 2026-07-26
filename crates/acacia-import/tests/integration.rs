#![cfg(feature = "import-worker-fixtures")]

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_bytes, AssetKey, AssetRegistry, ImportManifest, ImportRecord, ImportRole, ImportTarget,
    ManifestOutput,
};
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

mod support;

// Generate a unique temp directory path using a random AssetId.
fn make_temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir()
        .join(format!("acacia-integ-{}-{}", label, id))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir.canonicalize().expect("canonical temp dir")
}

fn test_service(asset_dir: &Path) -> ProjectImportService {
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    support::import_service(
        asset_dir
            .parent()
            .expect("asset directory has project root"),
        target,
        &[],
    )
}

fn import_record(service: &ProjectImportService, source_path: &str) -> ImportRecord {
    let source_key = AssetKey::project(source_path).expect("canonical project source key");
    service
        .begin()
        .expect("open import transaction")
        .manifest()
        .get(&source_key)
        .cloned()
        .unwrap_or_else(|| panic!("manifest record for {source_path}"))
}

fn primary_output(record: &ImportRecord, asset_id: AssetId) -> &ManifestOutput {
    record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id && output.subasset.is_none())
        .unwrap_or_else(|| panic!("primary manifest output for {asset_id}"))
}

fn resolved_output_path(service: &ProjectImportService, asset_id: AssetId) -> PathBuf {
    service
        .begin()
        .expect("open import transaction")
        .output_path(asset_id)
        .expect("resolve import output")
        .expect("import output exists")
}

fn registry_snapshot(service: &ProjectImportService) -> AssetRegistry {
    service
        .begin()
        .expect("open import transaction")
        .registry()
        .clone()
}

fn manifest_snapshot(service: &ProjectImportService) -> ImportManifest {
    service
        .begin()
        .expect("open import transaction")
        .manifest()
        .clone()
}

include!("integration/importing.rs");
include!("integration/lifecycle.rs");
