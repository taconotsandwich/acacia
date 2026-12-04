use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::cargo_hack::SourceSnapshot;

/// Where a run builds, in the checkout's target directory.
const BUILD_DIR: &str = "target/mutants/build";

/// A mutation run's disposable copy of the tracked source, and the build
/// directory of its own the run compiles in.
///
/// The copy lives in TMPDIR, which may be memory with a quota, while a build
/// of a mutated workspace is as large as any other; so the build goes to the
/// checkout's target, on disk. The copy keeps the sources' times, which can
/// precede the last mutant's build, so an earlier run's build could link its
/// mutated code: a run starts with the directory empty, and removes it when
/// dropped, while the copy still holds the checkout's snapshot lock.
pub(super) struct Scratch {
    pub(super) snapshot: SourceSnapshot,
    build: PathBuf,
}

impl Scratch {
    /// The copy goes under `temporary`: TMPDIR for a run, a root a test owns
    /// for a test's throwaway checkout.
    pub(super) fn prepare(root: &Path, temporary: &Path) -> Result<Self, String> {
        let snapshot = SourceSnapshot::prepare(root, temporary, 1, Command::output)?.discard_on_drop();
        let root = dunce::canonicalize(root).map_err(|error| format!("resolve {}: {error}", root.display()))?;
        let build = root.join(BUILD_DIR);
        remove(&build)?;
        Ok(Self { snapshot, build })
    }

    /// `command` runs in the copy and builds in the run's own directory.
    pub(super) fn configure(&self, command: &mut Command) {
        self.snapshot.configure(command);
        command
            .env("CARGO_TARGET_DIR", &self.build)
            .env("CARGO_BUILD_BUILD_DIR", self.build.join("build"));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = remove(&self.build) {
            eprintln!("{error}");
        }
    }
}

fn remove(build: &Path) -> Result<(), String> {
    match fs::remove_dir_all(build) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("remove mutation build {}: {error}", build.display()))
        }
        _ => Ok(()),
    }
}
