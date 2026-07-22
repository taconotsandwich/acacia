use std::fs;
use std::path::PathBuf;

use acacia_asset::{hash_bytes, AssetRegistry, ImportManifest, ImportRecord, ManifestOutput};
use acacia_core::AssetId;
use acacia_import::{CopyImporter, ImportPipeline};

// Generate a unique temp directory path using a random AssetId.
fn make_temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-integ-{}-{}", label, id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn import_record<'a>(pipeline: &'a ImportPipeline, source_path: &str) -> &'a ImportRecord {
    pipeline
        .manifest()
        .get_for_profile(source_path, "desktop")
        .unwrap_or_else(|| panic!("manifest record for {source_path} (desktop)"))
}

fn primary_output(record: &ImportRecord, asset_id: AssetId) -> &ManifestOutput {
    record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id && output.subasset.is_none())
        .unwrap_or_else(|| panic!("primary manifest output for {asset_id}"))
}

include!("integration/importing.rs");
include!("integration/lifecycle.rs");
