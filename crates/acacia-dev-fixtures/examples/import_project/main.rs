//! Measures cold project import, imported asset/byte counts, and warm unchanged
//! re-import on an isolated copy of `samples/sample-core`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use acacia_asset::{ImportTarget, ProjectImportStore, RuntimeRole, Sha256Digest};
use acacia_benchmark_support::{record_measurement, set_case};
use acacia_dev_fixtures::bench_project::{
    SAMPLE_CORE_REL, copy_clean_project_tree, validate_project_layout, workspace_root,
};
use acacia_import::{ImportOutcome, ProjectImportService};
use acacia_paths::install::{InstallLayout, Tool};
use serde::{Deserialize, Serialize};

const WORKER_ENV: &str = "ACACIA_IMPORT_FIXTURE_WORKER_PATH";

#[derive(Debug, Deserialize, Serialize)]
struct PreparedImportProject {
    project_subdir: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct ImportMetrics {
    cold_ns: u128,
    unchanged_ns: u128,
    asset_count: usize,
    total_bytes: u64,
}

#[cfg(not(test))]
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [action, root, destination] if action == "prepare" => prepare(Path::new(root), Path::new(destination)),
        [action, destination] if action == "run" => run(Path::new(destination)),
        [flag] if flag == "--check" => check_workspace(),
        _ => Err("expected prepare ROOT DEST, run DEST, or --check".to_string()),
    };
    acacia_dev_support::task_exit(result)
}

#[cfg(test)]
#[allow(dead_code)]
fn main() -> ExitCode {
    ExitCode::SUCCESS
}

#[cfg_attr(test, allow(dead_code))]
fn prepare(root: &Path, destination: &Path) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("import fixture preparation is forbidden during measurement".to_string());
    }
    let source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&source).map_err(|error| error.to_string())?;
    ensure_worker_available()?;

    let staged_project = destination.join("sample-core");
    if staged_project.exists() {
        fs::remove_dir_all(&staged_project)
            .map_err(|err| format!("clean staged project {}: {err}", staged_project.display()))?;
    }
    copy_clean_project_tree(&source, &staged_project).map_err(|error| error.to_string())?;

    let metadata_path = destination.join("prepared.json");
    let prepared = PreparedImportProject {
        project_subdir: "sample-core".to_string(),
    };
    let bytes = serde_json::to_vec_pretty(&prepared)
        .map_err(|err| format!("serialize prepared import fixture {}: {err}", metadata_path.display()))?;
    fs::write(&metadata_path, bytes)
        .map_err(|err| format!("write prepared import fixture {}: {err}", metadata_path.display()))?;
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn run(destination: &Path) -> Result<(), String> {
    let prepared_project = resolve_prepared_project(destination)?;
    let scratch = tempfile::tempdir().map_err(|err| format!("create temporary import workspace: {err}"))?;
    let work_project = scratch.path().join("sample-core");
    copy_clean_project_tree(&prepared_project, &work_project).map_err(|error| error.to_string())?;
    let metrics = measure_project_import(&work_project)?;

    set_case("import.project.cold");
    record_measurement("nanoseconds", metrics.cold_ns as f64);
    set_case("import.project.cold.assets");
    record_measurement("count", metrics.asset_count as f64);
    set_case("import.project.cold.bytes");
    record_measurement("bytes", metrics.total_bytes as f64);
    set_case("import.project.unchanged");
    record_measurement("nanoseconds", metrics.unchanged_ns as f64);
    Ok(())
}

#[cfg(not(test))]
fn check_workspace() -> Result<(), String> {
    let root = workspace_root().map_err(|error| error.to_string())?;
    let source = root.join(SAMPLE_CORE_REL);
    validate_project_layout(&source).map_err(|error| error.to_string())?;
    let scratch = tempfile::tempdir().map_err(|err| format!("create check scratch directory: {err}"))?;
    let dest = scratch.path().join("prepared");
    fs::create_dir_all(&dest).map_err(|err| format!("create prepared dir {}: {err}", dest.display()))?;
    if ensure_worker_available().is_ok() {
        prepare(&root, &dest)?;
        let project = resolve_prepared_project(&dest)?;
        let work_copy = scratch.path().join("work");
        copy_clean_project_tree(&project, &work_copy).map_err(|error| error.to_string())?;
        if sibling_worker_exists() {
            let metrics = measure_project_import(&work_copy)?;
            println!(
                "import-project check ok: assets={} bytes={} cold={}ns unchanged={}ns",
                metrics.asset_count, metrics.total_bytes, metrics.cold_ns, metrics.unchanged_ns
            );
            return Ok(());
        }
    } else {
        copy_clean_project_tree(&source, &dest.join("sample-core")).map_err(|error| error.to_string())?;
    }
    println!("import-project fixture layout check ok");
    Ok(())
}

#[cfg_attr(test, allow(dead_code))]
fn sibling_worker_exists() -> bool {
    InstallLayout::current().is_some_and(|layout| layout.tool(Tool::ImportWorker).is_file())
}

#[cfg_attr(test, allow(dead_code))]
fn ensure_worker_available() -> Result<(), String> {
    if sibling_worker_exists() {
        return Ok(());
    }
    if let Some(env_path) = std::env::var_os(WORKER_ENV)
        && Path::new(&env_path).is_file()
    {
        return Ok(());
    }
    let expected = InstallLayout::current()
        .map(|layout| layout.tool(Tool::ImportWorker))
        .unwrap_or_else(|| PathBuf::from("acacia-import-worker"));
    Err(format!(
        "import fixture worker was not found at {} or in {WORKER_ENV}",
        expected.display()
    ))
}

fn resolve_prepared_project(destination: &Path) -> Result<PathBuf, String> {
    let metadata_path = destination.join("prepared.json");
    let bytes = fs::read(&metadata_path)
        .map_err(|err| format!("read prepared import fixture {}: {err}", metadata_path.display()))?;
    let prepared: PreparedImportProject = serde_json::from_slice(&bytes)
        .map_err(|err| format!("parse prepared import fixture {}: {err}", metadata_path.display()))?;
    let project_dir = destination.join(&prepared.project_subdir);
    validate_project_layout(&project_dir).map_err(|error| error.to_string())?;
    Ok(project_dir)
}

#[cfg_attr(test, allow(dead_code))]
fn measure_project_import(project_dir: &Path) -> Result<ImportMetrics, String> {
    let target = ImportTarget::editor();
    let cold_start = Instant::now();
    let service = ProjectImportService::open(project_dir, RuntimeRole::Client, &target)
        .map_err(|err| format!("open import service for {}: {err}", project_dir.display()))?;
    let cold_outcomes = service
        .import_all()
        .map_err(|err| format!("execute cold project import: {err}"))?;
    let cold_ns = cold_start.elapsed().as_nanos();

    if cold_outcomes.is_empty() || cold_outcomes.iter().all(ImportOutcome::is_skipped) {
        let _ = service.shutdown();
        return Err("cold project import did not execute any asset importer".to_string());
    }

    let (asset_count, total_bytes) = summarize_imported_outputs(project_dir, &target)?;

    let warm_start = Instant::now();
    let warm_outcomes = service
        .import_all()
        .map_err(|err| format!("execute warm unchanged re-import: {err}"))?;
    let unchanged_ns = warm_start.elapsed().as_nanos();

    service
        .shutdown()
        .map_err(|err| format!("shut down import service: {err}"))?;

    if !warm_outcomes.iter().all(ImportOutcome::is_skipped) {
        return Err("warm unchanged re-import re-ran at least one asset importer".to_string());
    }

    Ok(ImportMetrics {
        cold_ns,
        unchanged_ns,
        asset_count,
        total_bytes,
    })
}

fn summarize_imported_outputs(project_dir: &Path, target: &ImportTarget) -> Result<(usize, u64), String> {
    let store = ProjectImportStore::open(project_dir)
        .map_err(|err| format!("open import store in {}: {err}", project_dir.display()))?;
    let manifest = store
        .manifest(target)
        .ok_or_else(|| format!("import manifest missing target {}", target.cache_key()))?;

    let mut asset_count = 0usize;
    let mut unique_objects = BTreeSet::<Sha256Digest>::new();
    for record in manifest.all_records() {
        for output in &record.outputs {
            asset_count += 1;
            unique_objects.insert(output.object_sha256.clone());
        }
    }
    if asset_count == 0 {
        return Err("cold project import produced zero manifest outputs".to_string());
    }

    let mut total_bytes = 0u64;
    for digest in &unique_objects {
        let object_path = store.object_path(digest);
        let metadata = fs::metadata(&object_path)
            .map_err(|err| format!("stat imported object {}: {err}", object_path.display()))?;
        total_bytes = total_bytes
            .checked_add(metadata.len())
            .ok_or_else(|| "imported object byte total overflowed u64".to_string())?;
    }
    if total_bytes == 0 {
        return Err("cold project import produced zero object bytes".to_string());
    }
    Ok((asset_count, total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{
        AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity,
        ImporterImplementation, ImporterSettings, ManifestOutput, hash_bytes,
    };
    use acacia_core::AssetId;

    #[test]
    fn summarize_imported_outputs_deduplicates_object_bytes() {
        let scratch = tempfile::tempdir().unwrap();
        let project = scratch.path();
        let target = ImportTarget::editor();
        let mut write = ProjectImportStore::begin_write(project).unwrap();
        let savepoint = write.begin_savepoint().unwrap();
        let file = savepoint.output_dir().join("payload.bin");
        let payload = b"0123456789abcdef";
        fs::write(&file, payload).unwrap();
        let prepared = savepoint.prepare(&[file]).unwrap();
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        let id_a = AssetId::from_stable_name("import-project-test-a");
        let id_b = AssetId::subasset(id_a, "sub");
        let importer = ImporterActionIdentity::new(
            "node",
            "1",
            "node",
            "acacia-core",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap();
        let record = ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    id_a,
                    AssetKey::project("assets/a.acacia").unwrap(),
                    hash_bytes(b"source-a"),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                importer,
            )
            .unwrap(),
            outputs: vec![
                ManifestOutput {
                    asset_id: id_a,
                    subasset: None,
                    type_name: "Node".to_string(),
                    object_sha256: digest.clone(),
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
                ManifestOutput {
                    asset_id: id_b,
                    subasset: Some("sub".to_string()),
                    type_name: "Node".to_string(),
                    object_sha256: digest,
                    dependencies: Vec::new(),
                    references: Vec::new(),
                },
            ],
        };
        write.manifest_mut(&target).upsert(record).unwrap();
        write.publish_savepoint(prepared).unwrap();
        write.commit().unwrap();

        let (count, bytes) = summarize_imported_outputs(project, &target).unwrap();
        assert_eq!(count, 2);
        assert_eq!(bytes, payload.len() as u64);
    }

    #[test]
    fn resolve_prepared_project_validates_staged_layout() {
        let root = workspace_root().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let dest = scratch.path();
        copy_clean_project_tree(&root.join(SAMPLE_CORE_REL), &dest.join("sample-core")).unwrap();
        let prepared = PreparedImportProject {
            project_subdir: "sample-core".to_string(),
        };
        fs::write(dest.join("prepared.json"), serde_json::to_vec(&prepared).unwrap()).unwrap();

        let resolved = resolve_prepared_project(dest).unwrap();
        assert_eq!(resolved, dest.join("sample-core"));
    }
}
