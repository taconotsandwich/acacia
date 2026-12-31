//! The folder that the games of one run start from.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_asset::RuntimeRole;
use acacia_project::play_plan::InstanceTarget;

/// The folder below the builds of a project that holds the folder of each run.
const RUNS: &str = "runs";

/// The folder of one run of the games of a project,
/// `builds/runs/<process id>-<count>`. Each game that the run builds is
/// bundled there in place of the `bundle` folder of its product, so no other
/// build replaces what a game of the run starts from. A build still stages
/// its product, and keeps the caches that make the next one incremental, where
/// every run finds them.
///
/// The folder goes when this drops. The folder of a run whose process ended
/// first, such as one that was killed, goes with the next run of the project.
#[derive(Debug)]
pub(super) struct RunFolder {
    path: PathBuf,
}

impl RunFolder {
    /// A folder of its own for a run of the project at `project_dir`, which
    /// the first bundle of the run makes.
    pub(super) fn new(project_dir: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let runs = acacia_paths::project_builds_dir(project_dir).join(RUNS);
        remove_ended(&runs);
        loop {
            let count = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = runs.join(format!("{}-{count}", std::process::id()));
            // A folder of this name is left from a process that had the same
            // id; it goes once this process has ended.
            if !path.exists() {
                return Self { path };
            }
        }
    }

    /// Where the bundle of the game of `role` that runs on `target` goes.
    pub(super) fn bundle_dir(&self, role: RuntimeRole, target: InstanceTarget) -> PathBuf {
        let target = match target {
            InstanceTarget::Native => "native",
            InstanceTarget::Web => "web",
        };
        self.path.join(format!("{}-{target}", role.as_str()))
    }
}

impl Drop for RunFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Remove the folder of each run in `runs` whose process has ended. A folder
/// whose process cannot be told, or that cannot be removed, is left for a later
/// run.
fn remove_ended(runs: &Path) {
    let Ok(entries) = std::fs::read_dir(runs) else {
        return;
    };
    for entry in entries.flatten() {
        let process = entry.file_name().to_str().and_then(process_of);
        if process.is_some_and(|process| matches!(acacia_process_supervisor::process_is_running(process), Ok(false))) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The process of the run whose folder is named `name`.
fn process_of(name: &str) -> Option<u32> {
    let (process, count) = name.split_once('-')?;
    count.parse::<u64>().ok()?;
    process.parse().ok()
}
