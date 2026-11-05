use alloc::sync::Arc;
use core::time::Duration;
use std::fs::OpenOptions;
use std::process::{Command, Output};
use std::sync::Barrier;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;

use acacia_file_lock::FileLock;

use super::fence::ProjectImportFenceGuard;
use super::layout::StoreLayout;
use super::process_gate::{WaiterKind, wait_for_waiter};
use super::*;
use crate::AssetRegistryError;

const HELPER_ACTION: &str = "ACACIA_ASSET_FENCE_HELPER_ACTION";
const HELPER_PROJECT: &str = "ACACIA_ASSET_FENCE_HELPER_PROJECT";
const HELPER_ASSET: &str = "ACACIA_ASSET_FENCE_HELPER_ASSET";
const HELPER_TEST: &str =
    "project_import_store::fence_tests::project_import_write_fence_subprocess_helper";
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn opening_an_absent_store_does_not_create_import_directories_or_locks() {
    let project = tempfile::tempdir().expect("project");
    let imports = project.path().join("caches/imports");

    let store = ProjectImportStore::open(project.path()).expect("open absent store");

    assert!(store.generation_sha256().is_none());
    assert!(!imports.exists());
}

#[test]
fn populated_store_reopens_repeatedly_through_the_authoritative_lock() {
    let project = tempfile::tempdir().expect("project");
    ProjectImportStore::begin_write(project.path())
        .expect("seed writer")
        .commit()
        .expect("seed generation");

    let first = ProjectImportStore::open(project.path()).expect("first reopen");
    let first_generation = first.generation_sha256().expect("first generation").clone();
    drop(first);
    let second = ProjectImportStore::open(project.path()).expect("second reopen");

    assert_eq!(second.generation_sha256(), Some(&first_generation));
}

#[test]
fn ordinary_writers_on_different_threads_queue_within_the_process() {
    let project = tempfile::tempdir().expect("project");
    let project_root = Arc::new(project.path().to_path_buf());
    let barrier = Arc::new(Barrier::new(4));
    let writers = (0..4)
        .map(|writer_index| {
            let project_root = Arc::clone(&project_root);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                let mut write = ProjectImportStore::begin_write(project_root.as_path())?;
                let asset_path = format!("assets/concurrent-{writer_index}.bin");
                write
                    .registry_mut()
                    .register_authored_source(&asset_path, "TestAsset")?;
                write.commit()?;
                Ok::<(), AssetRegistryError>(())
            })
        })
        .collect::<Vec<_>>();
    let results = writers
        .into_iter()
        .map(|writer| writer.join().expect("writer thread did not panic"))
        .collect::<Vec<_>>();

    for (writer_index, result) in results.into_iter().enumerate() {
        assert!(
            result.is_ok(),
            "writer {writer_index} failed instead of queueing: {result:?}"
        );
    }
    let store = ProjectImportStore::open(project.path()).expect("read final store");
    for writer_index in 0..4 {
        let asset_path = format!("assets/concurrent-{writer_index}.bin");
        assert!(store.registry().lookup_by_path(&asset_path).is_some());
    }
}

#[test]
fn ordinary_writer_is_not_reentrant_on_the_same_thread() {
    let project = tempfile::tempdir().expect("project");
    let first = ProjectImportStore::begin_write(project.path()).expect("first writer");

    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    drop(first);
}

#[test]
fn reader_is_not_reentrant_with_writer_on_the_same_thread() {
    let project = tempfile::tempdir().expect("project");
    let writer = ProjectImportStore::begin_write(project.path()).expect("writer");

    assert!(matches!(
        ProjectImportStore::open(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    drop(writer);
}

#[test]
fn writer_is_not_reentrant_with_reader_on_the_same_thread() {
    let project = tempfile::tempdir().expect("project");
    ProjectImportStore::begin_write(project.path())
        .expect("seed writer")
        .commit()
        .expect("seed generation");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let reader = ProjectImportFenceGuard::acquire_shared(&layout)
        .expect("reader lease")
        .expect("populated store");

    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { .. })
    ));

    drop(reader);
}

#[test]
fn writer_owned_generation_reads_do_not_self_conflict() {
    let project = tempfile::tempdir().expect("project");
    let generation = ProjectImportStore::begin_write(project.path())
        .expect("seed writer")
        .commit()
        .expect("seed generation")
        .generation_sha256()
        .expect("generation digest")
        .clone();
    let write = ProjectImportStore::begin_write(project.path()).expect("owned writer");

    assert_eq!(
        write
            .open_generation(&generation)
            .expect("writer-owned generation read")
            .generation_sha256(),
        Some(&generation)
    );
}

#[test]
fn same_process_writer_waits_for_active_writer() {
    let project = tempfile::tempdir().expect("project");
    let first = ProjectImportStore::begin_write(project.path()).expect("first writer");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (result_tx, result_rx) = mpsc::channel();
    let contender = thread::spawn(move || {
        let result = ProjectImportStore::begin_write(project_root)
            .map(drop)
            .map_err(|error| error.to_string());
        result_tx.send(result).expect("send writer result");
    });

    wait_for_waiter(&layout.root, WaiterKind::Writer);
    assert!(matches!(result_rx.try_recv(), Err(TryRecvError::Empty)));
    drop(first);
    result_rx
        .recv_timeout(WAIT_TIMEOUT)
        .expect("writer result")
        .expect("waiting writer succeeds");
    contender.join().expect("writer thread");
}

#[test]
fn same_process_reader_waits_for_active_writer() {
    let project = tempfile::tempdir().expect("project");
    let write = ProjectImportStore::begin_write(project.path()).expect("active writer");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let project_root = project.path().to_owned();
    let (result_tx, result_rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let result = ProjectImportStore::open(project_root)
            .map(drop)
            .map_err(|error| error.to_string());
        result_tx.send(result).expect("send reader result");
    });

    wait_for_waiter(&layout.root, WaiterKind::Reader);
    assert!(matches!(result_rx.try_recv(), Err(TryRecvError::Empty)));
    drop(write);
    result_rx
        .recv_timeout(WAIT_TIMEOUT)
        .expect("reader result")
        .expect("waiting reader succeeds");
    reader.join().expect("reader thread");
}

#[test]
fn same_process_writer_waits_for_active_reader() {
    let project = tempfile::tempdir().expect("project");
    ProjectImportStore::begin_write(project.path())
        .expect("seed writer")
        .commit()
        .expect("seed generation");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    let reader = ProjectImportFenceGuard::acquire_shared(&layout)
        .expect("reader lease")
        .expect("populated store reader lease");
    let project_root = project.path().to_owned();
    let (result_tx, result_rx) = mpsc::channel();
    let writer = thread::spawn(move || {
        let result = ProjectImportStore::begin_write(project_root)
            .map(drop)
            .map_err(|error| error.to_string());
        result_tx.send(result).expect("send writer result");
    });

    wait_for_waiter(&layout.root, WaiterKind::Writer);
    assert!(matches!(result_rx.try_recv(), Err(TryRecvError::Empty)));
    drop(reader);
    result_rx
        .recv_timeout(WAIT_TIMEOUT)
        .expect("writer result")
        .expect("waiting writer succeeds");
    writer.join().expect("writer thread");
}

#[test]
fn file_lock_held_outside_process_gate_still_fails_fast() {
    let project = tempfile::tempdir().expect("project");
    let layout = StoreLayout::resolve(project.path()).expect("resolved store layout");
    layout.create_root().expect("create import store root");
    let lock_path = layout.lock();
    let _lease = FileLock::try_lock(
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .expect("open writer lock directly"),
    )
    .expect("hold writer lock directly");

    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportWriteFenceBusy { path }) if path == lock_path
    ));
}

#[cfg(unix)]
#[test]
fn writer_lock_symlink_fails_closed_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let project = tempfile::tempdir().expect("project");
    let imports = project.path().join("caches/imports");
    std::fs::create_dir_all(&imports).expect("create import root");
    let outside = project.path().join("outside-lock-target");
    std::fs::write(&outside, b"outside-lock-sentinel").expect("write lock target");
    symlink(&outside, imports.join(".writer.lock")).expect("link writer lock");

    assert!(ProjectImportStore::open(project.path()).is_err());
    assert!(ProjectImportStore::begin_write(project.path()).is_err());
    assert!(ProjectImportStore::acquire_write_fence(project.path()).is_err());
    assert_eq!(
        std::fs::read(&outside).expect("read lock target"),
        b"outside-lock-sentinel"
    );
}

#[cfg(unix)]
#[test]
fn recovery_marker_symlink_fails_closed_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let project = tempfile::tempdir().expect("project");
    drop(ProjectImportStore::begin_write(project.path()).expect("create import store"));
    let outside = project.path().join("outside-marker-target");
    std::fs::write(&outside, b"outside-marker-sentinel").expect("write marker target");
    symlink(&outside, project.path().join("caches/imports/.write-fence"))
        .expect("link recovery marker");

    assert!(ProjectImportStore::open(project.path()).is_err());
    assert!(ProjectImportStore::begin_write(project.path()).is_err());
    assert!(ProjectImportStore::acquire_write_fence(project.path()).is_err());
    assert_eq!(
        std::fs::read(&outside).expect("read marker target"),
        b"outside-marker-sentinel"
    );
}

#[test]
fn exclusive_fence_and_ordinary_writers_exclude_each_other() {
    let project = tempfile::tempdir().expect("project");
    let ordinary = ProjectImportStore::begin_write(project.path()).expect("ordinary writer");
    assert_eq!(
        run_helper(project.path(), "write", "assets/ordinary-blocked.bin")
            .status
            .code(),
        Some(41)
    );
    assert_eq!(
        run_helper(project.path(), "read", "assets/unused.bin")
            .status
            .code(),
        Some(42)
    );
    drop(ordinary);

    let mut fence =
        ProjectImportStore::acquire_write_fence(project.path()).expect("exclusive fence");
    assert_eq!(
        run_helper(project.path(), "write", "assets/fence-blocked.bin")
            .status
            .code(),
        Some(41)
    );
    assert_eq!(
        run_helper(project.path(), "read", "assets/unused.bin")
            .status
            .code(),
        Some(42)
    );
    let fenced = fence.begin_write().expect("fence-owned writer");
    fence.clear().expect("clear durable fence marker");
    drop(fence);
    assert_eq!(
        run_helper(project.path(), "write", "assets/fenced-write-blocked.bin")
            .status
            .code(),
        Some(41)
    );
    drop(fenced);
    let allowed = run_helper(project.path(), "write", "assets/allowed-after-fence.bin");
    assert!(
        allowed.status.success(),
        "writer after fence release failed: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
}

#[test]
fn marker_clear_sync_failure_is_retriable_under_the_exclusive_fence() {
    let project = tempfile::tempdir().expect("project");
    let mut fence =
        ProjectImportStore::acquire_write_fence(project.path()).expect("exclusive fence");
    fence.mark_pending().expect("publish durable marker");

    let error = fence
        .clear_after_removal_fault()
        .expect_err("injected post-removal failure");

    assert!(
        error
            .to_string()
            .contains("injected failure after project import fence marker removal")
    );
    assert!(fence.recovery_pending());
    assert_eq!(
        run_helper(project.path(), "write", "assets/retry-blocked.bin")
            .status
            .code(),
        Some(41)
    );
    fence.clear().expect("retry marker parent sync");
    assert!(!fence.recovery_pending());
    drop(fence);
    ProjectImportStore::begin_write(project.path()).expect("writer after clear retry");
}

#[test]
fn subprocess_crash_leaves_a_durable_marker_until_fenced_recovery() {
    let project = tempfile::tempdir().expect("project");
    let crash = run_helper(project.path(), "crash-after-fence", "assets/unused.bin");
    assert!(
        crash.status.success(),
        "fence crash helper failed: {}",
        String::from_utf8_lossy(&crash.stderr)
    );
    assert!(matches!(
        ProjectImportStore::begin_write(project.path()),
        Err(AssetRegistryError::ImportRecoveryPending { .. })
    ));
    assert!(matches!(
        ProjectImportStore::open(project.path()),
        Err(AssetRegistryError::ImportRecoveryPending { .. })
    ));

    let blocked = run_helper(project.path(), "write", "assets/blocked-after-crash.bin");
    assert_eq!(blocked.status.code(), Some(41));
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("recovery remains pending"));
    let blocked_read = run_helper(project.path(), "read", "assets/unused.bin");
    assert_eq!(blocked_read.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&blocked_read.stderr).contains("recovery remains pending"));

    let mut recovery =
        ProjectImportStore::acquire_write_fence(project.path()).expect("recovery fence");
    assert!(matches!(
        recovery.begin_write(),
        Err(AssetRegistryError::ImportRecoveryPending { .. })
    ));
    recovery
        .authorize_pending_recovery()
        .expect("authorize marker recovery");
    let recovered_write = recovery.begin_write().expect("recovery-owned write");
    drop(recovered_write);
    recovery.clear().expect("clear recovered marker");
    drop(recovery);

    let allowed = run_helper(project.path(), "write", "assets/allowed-after-recovery.bin");
    assert!(
        allowed.status.success(),
        "writer after recovery failed: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    let allowed_read = run_helper(project.path(), "read", "assets/unused.bin");
    assert!(
        allowed_read.status.success(),
        "reader after recovery failed: {}",
        String::from_utf8_lossy(&allowed_read.stderr)
    );
    assert!(
        ProjectImportStore::open(project.path())
            .expect("recovered store")
            .registry()
            .lookup_by_path("assets/allowed-after-recovery.bin")
            .is_some()
    );
}

fn run_helper(project: &Path, action: &str, asset_path: &str) -> Output {
    Command::new(std::env::current_exe().expect("current asset test executable"))
        .arg(HELPER_TEST)
        .arg("--exact")
        .arg("--ignored")
        .arg("--nocapture")
        .env(HELPER_ACTION, action)
        .env(HELPER_PROJECT, project)
        .env(HELPER_ASSET, asset_path)
        .output()
        .expect("run asset fence subprocess helper")
}

#[test]
#[ignore = "subprocess fixture for project import fence crash and contention tests"]
fn project_import_write_fence_subprocess_helper() {
    let Some(action) = std::env::var_os(HELPER_ACTION) else {
        return;
    };
    let project =
        PathBuf::from(std::env::var_os(HELPER_PROJECT).expect("fence helper project path"));
    match action.to_str().expect("UTF-8 fence helper action") {
        "crash-after-fence" => {
            let mut fence =
                ProjectImportStore::acquire_write_fence(&project).expect("helper fence");
            fence.mark_pending().expect("publish helper fence marker");
            std::process::exit(0);
        }
        "write" => {
            let result = (|| {
                let mut write = ProjectImportStore::begin_write(&project)?;
                let asset_path = std::env::var(HELPER_ASSET).expect("fence helper asset path");
                write
                    .registry_mut()
                    .register_authored_source(&asset_path, "TestAsset")?;
                write.commit()?;
                Ok::<(), AssetRegistryError>(())
            })();
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(41);
            }
        }
        "read" => {
            if let Err(error) = ProjectImportStore::open(&project) {
                eprintln!("{error}");
                std::process::exit(42);
            }
        }
        other => panic!("unknown fence helper action {other}"),
    }
}
