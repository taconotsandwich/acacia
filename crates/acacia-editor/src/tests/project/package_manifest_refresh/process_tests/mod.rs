use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::*;

const HELPER_ACTION: &str = "ACACIA_PACKAGE_REFRESH_HELPER_ACTION";
const HELPER_PROJECT: &str = "ACACIA_PACKAGE_REFRESH_HELPER_PROJECT";
const HELPER_TEST: &str = "project::package_manifest_refresh::process_tests::package_refresh_fence_subprocess_helper";

fn seed_project(project: &Path) -> Sha256Digest {
    std::fs::write(project.join("original.acaprj"), b"[project]\n").expect("write original manifest");
    let mut write = ProjectImportStore::begin_write(project).expect("begin seed write");
    write
        .registry_mut()
        .register_authored_source("assets/original.bin", "TestAsset")
        .expect("register original asset");
    write
        .commit()
        .expect("commit original generation")
        .generation_sha256()
        .expect("original generation")
        .clone()
}

fn run_helper(project: &Path, action: &str) -> Output {
    Command::new(std::env::current_exe().expect("current editor test executable"))
        .arg(HELPER_TEST)
        .arg("--exact")
        .arg("--ignored")
        .arg("--nocapture")
        .env(HELPER_ACTION, action)
        .env(HELPER_PROJECT, project)
        .output()
        .expect("run package refresh subprocess helper")
}

#[test]
fn subprocess_readers_cannot_complete_a_mixed_snapshot_and_writers_are_excluded() {
    let project = tempfile::tempdir().expect("project");
    let original_head = seed_project(project.path());
    let refresh =
        PackageManifestRefresh::begin(project.path(), |_| Ok(b"[project]\n".to_vec())).expect("begin refresh");
    refresh.publish_candidate().expect("publish candidate");

    let read = run_helper(project.path(), "read");
    assert_eq!(read.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&read.stderr).contains("active project fence"));
    let write = run_helper(project.path(), "write");
    assert_eq!(write.status.code(), Some(41));
    assert!(String::from_utf8_lossy(&write.stderr).contains("active project fence"));
    assert_eq!(
        refresh
            .write_fence
            .open()
            .expect("fenced original store")
            .generation_sha256(),
        Some(&original_head)
    );

    assert_eq!(
        refresh.rollback_manifest_only("subprocess contention proved"),
        Ok("subprocess contention proved".to_string())
    );
    let read_after_rollback = run_helper(project.path(), "read");
    assert!(
        read_after_rollback.status.success(),
        "reader after rollback failed: {}",
        String::from_utf8_lossy(&read_after_rollback.stderr)
    );
}

#[test]
fn subprocesses_fail_closed_between_head_and_manifest_recovery() {
    let project = tempfile::tempdir().expect("project");
    let original_head = seed_project(project.path());
    let original_manifest = std::fs::read(acacia_project::manifest::find_project_manifest(project.path()).unwrap())
        .expect("original manifest");
    let refresh = PackageManifestRefresh::begin(project.path(), |_| Ok(b"[project]\nversion = \"0.2.0\"\n".to_vec()))
        .expect("begin refresh");
    refresh.publish_candidate().expect("publish candidate");
    let mut write = refresh.begin_import_write().expect("begin candidate write");
    write
        .registry_mut()
        .register_authored_source("assets/candidate.bin", "TestAsset")
        .expect("register candidate asset");
    let candidate_head = write
        .candidate_generation_sha256()
        .expect("predict candidate generation");
    refresh
        .record_candidate_head(Some(&candidate_head))
        .expect("record candidate HEAD");
    write.commit().expect("publish candidate generation");
    drop(refresh);

    recover_interrupted_with_fault(project.path(), RecoveryFault::RestoreManifest).expect_err("manifest restore fault");

    let read = run_helper(project.path(), "read");
    assert_eq!(read.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&read.stderr).contains("recovery remains pending"));
    let write = run_helper(project.path(), "write");
    assert_eq!(write.status.code(), Some(41));
    assert!(String::from_utf8_lossy(&write.stderr).contains("recovery remains pending"));

    assert_eq!(
        recover_interrupted_package_refresh(project.path()).expect("retry recovery"),
        PackageRefreshRecoveryOutcome::RolledBack
    );
    let recovered = ProjectImportStore::open(project.path()).expect("recovered store");
    assert_eq!(recovered.generation_sha256(), Some(&original_head));
    assert_eq!(
        std::fs::read(acacia_project::manifest::find_project_manifest(std::path::Path::new(&project.path())).unwrap())
            .expect("restored manifest"),
        original_manifest
    );
    let read_after_recovery = run_helper(project.path(), "read");
    assert!(
        read_after_recovery.status.success(),
        "reader after recovery failed: {}",
        String::from_utf8_lossy(&read_after_recovery.stderr)
    );
}

#[test]
#[ignore = "subprocess fixture for package refresh fence tests"]
fn package_refresh_fence_subprocess_helper() {
    let Some(action) = std::env::var_os(HELPER_ACTION) else {
        return;
    };
    let project = PathBuf::from(std::env::var_os(HELPER_PROJECT).expect("package refresh helper project"));
    match action.to_str().expect("UTF-8 package refresh action") {
        "read" => {
            let result = (|| {
                let manifest = std::fs::read(
                    acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap(),
                )?;
                let store = ProjectImportStore::open(&project)?;
                println!(
                    "manifest-bytes={} head={}",
                    manifest.len(),
                    display_head(store.generation_sha256())
                );
                Ok::<(), acacia_asset::AssetRegistryError>(())
            })();
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(42);
            }
        }
        "write" => {
            let result = (|| {
                let mut write = ProjectImportStore::begin_write(&project)?;
                write
                    .registry_mut()
                    .register_authored_source("assets/subprocess.bin", "TestAsset")?;
                write.commit()?;
                Ok::<(), acacia_asset::AssetRegistryError>(())
            })();
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(41);
            }
        }
        other => panic!("unknown package refresh helper action {other}"),
    }
}
