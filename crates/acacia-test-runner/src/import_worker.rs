use std::path::PathBuf;
#[cfg(any(feature = "build", test))]
use std::{fs, io, path::Path};

#[cfg(any(feature = "build", test))]
use acacia_file_lock::FileLock;
use acacia_paths::install::{InstallLayout, Tool};
#[cfg(any(feature = "build", test))]
use acacia_process_supervisor::write_executable;

/// The import worker the running tool ships, where `acacia build` finds it.
pub(crate) fn installed() -> Result<PathBuf, String> {
    InstallLayout::current()
        .map(|layout| layout.tool(Tool::ImportWorker))
        .ok_or_else(|| "locate the running Acacia executable to find its import worker".to_owned())
}

/// Puts the prebuilt fixture import worker named by
/// `ACACIA_IMPORT_FIXTURE_WORKER_PATH` beside the running test executable, the
/// place the production resolution looks, so project tests that import find it.
#[cfg(feature = "build")]
pub fn stage_import_worker() {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture import worker"),
    );
    let destination = installed().expect("the test executable's install layout");
    stage_import_worker_to(&source, &destination);
}

/// Leaves a worker with the same bytes in place. A starting worker hashes its
/// own executable, which fails once the file is replaced, and a test running
/// beside this one may be starting the staged worker. The lock lets one caller
/// at a time look and replace, across threads and processes.
#[cfg(any(feature = "build", test))]
fn stage_import_worker_to(source: &Path, destination: &Path) {
    let failed = |error: io::Error| -> ! { panic!("stage import worker {}: {error}", source.display()) };
    let parent = destination
        .parent()
        .expect("import worker destination has a parent directory");
    let worker = fs::read(source).unwrap_or_else(|error| failed(error));
    let _staging = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(parent.join(".acacia-import-worker.lock"))
        .and_then(FileLock::lock)
        .unwrap_or_else(|error| failed(error));
    if fs::read(destination).is_ok_and(|staged| staged == worker) {
        return;
    }
    let staging = parent.join(format!(".acacia-import-worker-{}.tmp", uuid::Uuid::new_v4()));
    let written = write_executable(&staging, worker.as_slice()).and_then(|()| fs::rename(&staging, destination));
    if let Err(error) = written {
        let _ = fs::remove_file(&staging);
        failed(error);
    }
}

#[cfg(test)]
#[path = "tests/import_worker.rs"]
mod tests;
