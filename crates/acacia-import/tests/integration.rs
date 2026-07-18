use std::fs;
use std::path::PathBuf;

use acacia_asset::{hash_bytes, AssetRegistry, ImportManifest};
use acacia_core::AssetId;
use acacia_import::{CopyImporter, ImportPipeline};

// Generate a unique temp directory path using a random AssetId.
fn make_temp_dir(label: &str) -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-integ-{}-{}", label, id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

include!("integration/importing.rs");
include!("integration/lifecycle.rs");
