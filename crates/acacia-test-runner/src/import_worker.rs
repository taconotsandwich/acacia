use std::{fs, path::PathBuf};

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
pub fn stage_import_worker() {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture import worker"),
    );
    let destination = installed().expect("the test executable's install layout");
    fs::copy(&source, &destination).unwrap_or_else(|error| panic!("stage import worker {}: {error}", source.display()));
}
