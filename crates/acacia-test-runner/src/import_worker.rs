use std::path::PathBuf;
#[cfg(any(feature = "build", test))]
use std::{fs, path::Path};

use acacia_paths::install::{InstallLayout, Tool};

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

#[cfg(any(feature = "build", test))]
fn stage_import_worker_to(source: &Path, destination: &Path) {
    // Copying a file onto itself truncates the target before reading from it.
    if destination.exists()
        && let (Ok(source_canonical), Ok(destination_canonical)) =
            (fs::canonicalize(source), fs::canonicalize(destination))
        && source_canonical == destination_canonical
    {
        return;
    }
    // Stage through a sibling temp file and rename so concurrent test
    // processes never observe a half-written worker executable.
    let parent = destination
        .parent()
        .expect("import worker destination has a parent directory");
    let staging = parent.join(format!(".acacia-import-worker-{}.tmp", uuid::Uuid::new_v4()));
    if let Err(error) = fs::copy(source, &staging) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
    if let Err(error) = fs::rename(&staging, destination) {
        let _ = fs::remove_file(&staging);
        panic!("stage import worker {}: {error}", source.display());
    }
}

#[cfg(test)]
#[path = "tests/import_worker.rs"]
mod tests;
