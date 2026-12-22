use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use acacia_asset::{
    AssetKey, AssetRegistry, ImportManifest, ImportRecord, ImportRole, ImportTarget, ManifestOutput, RuntimeRole,
    hash_bytes,
};
use acacia_core::AssetId;
use acacia_import::{ImportPreparationControl, ProjectImportService, RegistryValidationMode};
use acacia_import_protocol::ImportFailureKind;
use acacia_process_supervisor::ProcessRunErrorKind;

use crate::support;

/// The project assets directory of a fresh project under the system temp
/// directory, removed with the project when the value drops.
struct TestDir {
    path: PathBuf,
    _root: tempfile::TempDir,
}

impl std::ops::Deref for TestDir {
    type Target = PathBuf;

    fn deref(&self) -> &PathBuf {
        &self.path
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

fn make_temp_dir(label: &str) -> TestDir {
    let root = tempfile::Builder::new()
        .prefix(&format!("acacia-integ-{label}-"))
        .tempdir()
        .expect("create temp dir");
    let dir = root.path().join("assets");
    fs::create_dir_all(&dir).expect("create assets dir");
    let path = dir.canonicalize().expect("canonical temp dir");
    TestDir { path, _root: root }
}

fn test_service(asset_dir: &Path) -> ProjectImportService {
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    support::import_service(
        asset_dir.parent().expect("asset directory has project root"),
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
    service.begin().expect("open import transaction").registry().clone()
}

fn manifest_snapshot(service: &ProjectImportService) -> ImportManifest {
    service.begin().expect("open import transaction").manifest().clone()
}

include!("integration/importing.rs");
include!("integration/lifecycle.rs");
