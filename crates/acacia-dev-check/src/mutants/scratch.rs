use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_fixtures::import_artifacts::worker_sibling;

use crate::cargo_hack::SourceSnapshot;

/// Where a run builds, in the checkout's target directory.
const BUILD_DIR: &str = "target/mutants/build";

/// The profile's folder of test executables, under a target directory.
const TEST_DEPS: &str = "debug/deps";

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
    root: PathBuf,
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
        Ok(Self { snapshot, root, build })
    }

    /// Where cargo puts what it compiles, test executables among it.
    fn intermediates(&self) -> PathBuf {
        self.build.join("build")
    }

    /// `command` runs in the copy and builds in the run's own directory.
    pub(super) fn configure(&self, command: &mut Command) {
        self.snapshot.configure(command);
        command
            .env("CARGO_TARGET_DIR", &self.build)
            .env("CARGO_BUILD_BUILD_DIR", self.intermediates());
    }
}

impl Scratch {
    /// Makes each of `folders` that exists appear at its place in the copy,
    /// as a link to the checkout's folder, until the result is dropped. The
    /// tests find the fixtures a baseline's producers built where they look
    /// for them, relative to the tree they run in, and the checkout's folders
    /// stay the one copy. A folder inside another one is reached through it.
    pub(super) fn link_folders(&self, folders: &BTreeSet<PathBuf>) -> Result<FolderLinks, String> {
        let mut links = FolderLinks(Vec::new());
        for folder in folders {
            let Ok(relative) = folder.strip_prefix(&self.root) else {
                continue;
            };
            if !folder.is_dir() || links.0.iter().any(|(_, linked)| folder.starts_with(linked)) {
                continue;
            }
            let link = self.snapshot.source().join(relative);
            place(folder, &link, "build folder", "the mutation copy")?;
            links.0.push((link, folder.clone()));
        }
        Ok(links)
    }

    /// Makes the import worker the baseline's producers staged beside its
    /// test executables appear beside the mutants build's, as a link to it,
    /// until the result is dropped. It is looked for in each of `targets`, in
    /// order, as `staging_targets` lists them.
    pub(super) fn link_staged(&self, targets: &[PathBuf]) -> Result<FolderLinks, String> {
        let mut links = FolderLinks(Vec::new());
        let Some(staged) = targets
            .iter()
            .map(|target| worker_sibling(&target.join(TEST_DEPS)))
            .find(|staged| staged.is_file())
        else {
            return Ok(links);
        };
        let link = worker_sibling(&self.intermediates().join(TEST_DEPS));
        place(&staged, &link, "staged file", "the mutants build")?;
        links.0.push((link, staged));
        Ok(links)
    }
}

/// Where a baseline's test executables may be, in the order to look: the
/// target directories its steps name, then the one the caller's environment
/// names, then the checkout's `target`. A relative one is the checkout's.
pub(super) fn staging_targets(root: &Path, named: Vec<PathBuf>, inherited: Option<OsString>) -> Vec<PathBuf> {
    named
        .into_iter()
        .chain(inherited.map(PathBuf::from))
        .map(|target| root.join(target))
        .chain([root.join("target")])
        .collect()
}

/// Links `link` to `target`, making the folders above it; nothing else may
/// occupy `link`.
fn place(target: &Path, link: &Path, what: &str, place: &str) -> Result<(), String> {
    if fs::symlink_metadata(link).is_ok() {
        return Err(format!(
            "{what} {} is also in {place}; it cannot stand for the checkout's",
            link.display()
        ));
    }
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    symlink(target, link).map_err(|error| format!("link {}: {error}", link.display()))
}

/// The links `Scratch::link_folders` made, removed when dropped.
pub(super) struct FolderLinks(Vec<(PathBuf, PathBuf)>);

impl Drop for FolderLinks {
    fn drop(&mut self) {
        for (link, _) in &self.0 {
            if let Err(error) = fs::remove_file(link).or_else(|_| fs::remove_dir(link)) {
                eprintln!("remove {}: {error}", link.display());
            }
        }
    }
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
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
