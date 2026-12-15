use std::{
    collections::BTreeSet,
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

#[cfg(test)]
use acacia_engine_identity::capture;
const ENGINE_IDENTITY_ENV: &str = "ACACIA_ENGINE_IDENTITY";
const ENGINE_IDENTITY_FILE: &str = "engine-build.json";
use acacia_file_lock::{FileLock, TryLockError};
use cargo_metadata::Metadata;
use sha2::{Digest, Sha256};

use super::lockfile::Lockfile;

// Feature coverage checks claim the first free cache and snapshot lock per
// checkout when ACACIA_CHECK_JOBS > 1. A single lane keeps the original
// unsuffixed paths and blocking lock. Ordinary Cargo steps never use these
// caches. Each lane's source copy stays under the temporary root its caller
// names, TMPDIR for feature checks, between rows and runs, until its
// checkout is gone.
const TARGET_DIR: &str = "target/acacia-dev/feature-coverage";
const LOCK_FILE: &str = "target/acacia-dev/feature-coverage.lock";
const OWNER_FILE: &str = ".acacia-feature-coverage-owner";
const REFRESH_MARKER: &str = ".acacia-feature-coverage-refreshing";
const COPY_PREFIX: &str = "acacia-feature-coverage-";

pub(crate) struct SourceSnapshot {
    source: PathBuf,
    target: PathBuf,
    lockfile: Lockfile,
    identity: Option<String>,
    discard_on_drop: bool,
    // Held through preparation and the whole feature row.
    _lock: FileLock,
}

impl SourceSnapshot {
    /// Copies the checkout at `root` into its lane's copy under `temporary`.
    /// The copy outlives the snapshot, keyed by the checkout's path, so a
    /// real checkout names TMPDIR and reuses its copy; a throwaway checkout
    /// names a root it owns, and its copies go with that root. Copies under
    /// `temporary` whose checkout is gone are removed first.
    pub(crate) fn prepare(
        root: &Path,
        temporary: &Path,
        lanes: usize,
        mut run: impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Self, String> {
        // Cargo passes these paths to native build tools. Keep canonical
        // locations without Windows' verbatim prefix when ordinary paths work:
        // tools such as nasm-rs append forward slashes to their include paths.
        let caller = dunce::canonicalize(root).map_err(|error| error.to_string())?;
        let temporary = dunce::canonicalize(temporary)
            .map_err(|error| format!("resolve the temporary root {}: {error}", temporary.display()))?;
        if temporary.starts_with(&caller) {
            return Err(
                "disposable feature workspace must be outside caller sources; choose an external TMPDIR".to_owned(),
            );
        }
        remove_orphaned_copies(&temporary);
        let lockfile = Lockfile::read(root)?;
        let (lane, lock) = claim_lane(&caller, lanes)?;
        eprintln!("feature-check: lane {} of {lanes}", lane.unwrap_or(0));
        // Cargo records a file that a crate reads from outside its package,
        // such as an `include!` of a workspace file, by its absolute path. A
        // new copy path per check would make every such crate dirty, so each
        // checkout lane keeps one path, and its checks take turns.
        let source = source_path(&temporary, &caller, lane);
        let mut snapshot = Self {
            source,
            target: target_path(&caller, lane),
            lockfile,
            identity: None,
            discard_on_drop: false,
            _lock: lock,
        };
        let paths = acacia_dev_support::git_source_files::enumerate(
            root,
            ["--", "."],
            "enumerate feature-check sources",
            "feature-check source path is not UTF-8",
            &mut run,
            Some,
        )
        .map_err(|error| error.to_string())?;
        refresh_source(&caller, &snapshot.source, &paths)?;
        snapshot.prepare_native_sources(&caller, &mut run)?;
        // Export the caller's Git identity before Cargo sees sources without
        // .git. Generic fixture workspaces have no engine identity package.
        // Without .git the identity build script would watch this snapshot's
        // stamp, which every check writes anew, and rerun with all its
        // dependents each time; the environment value stays equal instead.
        if snapshot
            .source
            .join("crates/acacia-engine-identity/Cargo.toml")
            .is_file()
        {
            snapshot.capture_identity(root, &mut run)?;
        }
        let mut metadata = Command::new("cargo");
        metadata.args(["metadata", "--no-deps", "--format-version", "1"]);
        snapshot.configure(&mut metadata);
        let output = run(&mut metadata).map_err(|error| format!("inspect disposable feature workspace: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "inspect disposable feature workspace: {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let metadata: Metadata = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("parse disposable workspace metadata: {error}"))?;
        snapshot.validate_paths(&metadata)?;
        Ok(snapshot)
    }

    fn capture_identity(
        &mut self,
        root: &Path,
        run: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<(), String> {
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CARGO_BUILD_BUILD_DIR")
            .args([
                "run",
                "--quiet",
                "--locked",
                "-p",
                "acacia-dev-packages",
                "--target-dir",
            ])
            .arg(self.target.join("source-identity"))
            .args(["--", "capture-identity"])
            .arg(root)
            .arg(self.source.join(ENGINE_IDENTITY_FILE));
        let output = run(&mut command).map_err(|error| format!("capture engine identity: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "capture engine identity: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        self.identity = Some(
            String::from_utf8(output.stdout)
                .map_err(|error| error.to_string())?
                .trim()
                .to_owned(),
        );
        Ok(())
    }

    fn prepare_native_sources(
        &self,
        root: &Path,
        run: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<(), String> {
        let cache = root.join("vendor");
        if !self.source.join("crates/acacia-xatlas/Cargo.toml").is_file() {
            return Ok(());
        }
        // Export pinned native inputs into this lane's source copy using
        // the canonical offline preparer; never share mutable source files.
        // acacia-acl builds against acl and rtm, acacia-xatlas against xatlas.
        let mut command = Command::new("cmake");
        command
            .args(["-DACACIA_VENDOR_OFFLINE=ON", "-DACACIA_VENDOR_SOURCES=acl;rtm;xatlas"])
            .arg(format!("-DACACIA_VENDOR_CACHE_ROOT={}", cache.display()))
            .arg("-P")
            .arg(self.source.join(".config/vendor/sources.cmake"))
            .current_dir(&self.source);
        let output = run(&mut command).map_err(|error| format!("prepare disposable native sources: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "prepare disposable native sources: {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(())
    }

    fn validate_paths(&self, metadata: &Metadata) -> Result<(), String> {
        let source = self.source.canonicalize().map_err(|error| error.to_string())?;
        for package in &metadata.packages {
            self.require_internal(&source, package.manifest_path.as_std_path())?;
            for dependency in &package.dependencies {
                if let Some(path) = &dependency.path {
                    self.require_internal(&source, path.as_std_path())?;
                }
            }
            for target in &package.targets {
                self.require_internal(&source, target.src_path.as_std_path())?;
            }
        }
        Ok(())
    }

    fn require_internal(&self, root: &Path, path: &Path) -> Result<(), String> {
        let resolved = path
            .canonicalize()
            .map_err(|error| format!("resolve snapshot path {}: {error}", path.display()))?;
        if !resolved.starts_with(root) {
            return Err(format!(
                "feature check path escapes disposable source: {}",
                path.display()
            ));
        }
        Ok(())
    }

    /// The copy of the checkout's tracked source.
    pub(crate) fn source(&self) -> &Path {
        &self.source
    }

    pub(crate) fn configure(&self, command: &mut Command) {
        // Cargo keeps an incremental cache per crate and feature set. Across
        // every feature set of the workspace they outgrow the build artifacts
        // many times over, so these checks recheck a changed crate whole.
        command
            .current_dir(&self.source)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove(ENGINE_IDENTITY_ENV)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_TARGET_DIR", &self.target)
            .env("CARGO_BUILD_BUILD_DIR", self.target.join("build"));
        if let Some(identity) = &self.identity {
            command.env(ENGINE_IDENTITY_ENV, identity);
        }
    }

    pub(crate) fn configure_check(&self, command: &mut Command) {
        self.configure(command);
        command.arg("--target-dir").arg(&self.target);
    }

    pub(crate) fn discard_on_drop(mut self) -> Self {
        self.discard_on_drop = true;
        self
    }

    pub(crate) fn finish(self, succeeded: bool) -> Result<(), String> {
        if succeeded {
            self.require_lockfile()?;
        }
        Ok(())
    }

    /// The copy's lockfile still holds only what the caller's locks.
    pub(crate) fn require_lockfile(&self) -> Result<(), String> {
        Lockfile::read(&self.source)?.require_subset_of(&self.lockfile)
    }
}

impl Drop for SourceSnapshot {
    fn drop(&mut self) {
        // Remove destructive users' copies while the lane lock is still held.
        if self.discard_on_drop
            && let Err(error) = remove(&self.source)
        {
            eprintln!("remove disposable source snapshot: {error}");
        }
    }
}

fn refresh_source(root: &Path, source: &Path, paths: &BTreeSet<String>) -> Result<(), String> {
    let owner = source.join(OWNER_FILE);
    let marker = source.join(REFRESH_MARKER);
    let reusable = fs::symlink_metadata(source).is_ok_and(|metadata| metadata.is_dir())
        && fs::symlink_metadata(&owner).is_ok_and(|metadata| metadata.is_file())
        && fs::read(&owner).is_ok_and(|bytes| bytes == root.as_os_str().as_encoded_bytes())
        && fs::symlink_metadata(&marker).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    if reusable {
        fs::write(&marker, b"").map_err(|error| format!("mark feature source refresh: {error}"))?;
    }
    // Inspect the copy before writing through any of its directories.
    // A symlink or an unreadable tree requires a fresh copy instead.
    let retained = paths.iter().map(PathBuf::from).collect();
    let fresh = !reusable || prune_source(root, source, Path::new(""), &retained).is_err();
    if fresh {
        reset_source(source)?;
    }
    for relative in paths {
        copy_file(root, source, Path::new(relative))?;
    }
    if fresh {
        fs::write(&owner, root.as_os_str().as_encoded_bytes())
            .map_err(|error| format!("record feature source owner: {error}"))?;
    }
    fs::remove_file(&marker).map_err(|error| format!("finish feature source refresh: {error}"))
}

fn reset_source(source: &Path) -> Result<(), String> {
    // Invalidate ownership before removing the tree, so an interrupted reset
    // cannot leave an apparently reusable copy without its refresh marker.
    let owner = source.join(OWNER_FILE);
    if fs::symlink_metadata(source).is_ok_and(|metadata| metadata.is_dir())
        && fs::symlink_metadata(&owner).is_ok_and(|metadata| metadata.is_file())
    {
        fs::remove_file(&owner).map_err(|error| format!("invalidate feature source owner: {error}"))?;
    }
    remove(source)?;
    fs::create_dir(source).map_err(|error| format!("create feature workspace: {error}"))?;
    fs::write(source.join(REFRESH_MARKER), b"").map_err(|error| format!("mark feature source refresh: {error}"))
}

// Return whether the directory is empty after removing stale files. Never
// follow links in a retained copy, including links left by a failed row.
fn prune_source(root: &Path, source: &Path, relative: &Path, paths: &BTreeSet<PathBuf>) -> io::Result<bool> {
    let mut empty = true;
    for entry in fs::read_dir(source.join(relative))? {
        let entry = entry?;
        let relative = relative.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if prune_source(root, source, &relative, paths)? {
                fs::remove_dir(entry.path())?;
            } else {
                empty = false;
            }
        } else if !kind.is_file() {
            return Err(io::Error::other("feature source copy contains a non-file"));
        } else if relative == Path::new(OWNER_FILE)
            || relative == Path::new(REFRESH_MARKER)
            || (paths.contains(&relative) && root.join(&relative).is_file())
        {
            empty = false;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(empty)
}

fn copy_file(root: &Path, source: &Path, relative: &Path) -> Result<(), String> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(format!("source path is not repository-relative: {relative:?}"));
        };
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!("feature snapshot refuses source symlink: {}", path.display()));
            }
            // A tracked deletion is part of the caller's current source state.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("inspect {}: {error}", path.display())),
            Ok(_) => {}
        }
    }
    let destination = source.join(relative);
    let metadata = fs::metadata(&path).map_err(|error| format!("inspect {}: {error}", path.display()))?;
    let modified = metadata
        .modified()
        .map_err(|error| format!("read modification time for {}: {error}", path.display()))?;
    match fs::symlink_metadata(&destination) {
        Ok(copied) => {
            // cargo-hack can leave edited manifests with their original mtime.
            let same_contents = if matches!(
                relative.file_name().and_then(|name| name.to_str()),
                Some("Cargo.toml" | "Cargo.lock")
            ) {
                fs::read(&path)
                    .and_then(|contents| fs::read(&destination).map(|copy| contents == copy))
                    .map_err(|error| format!("compare {}: {error}", path.display()))?
            } else {
                true
            };
            let copied_modified = copied
                .modified()
                .map_err(|error| format!("read snapshot modification time: {error}"))?;
            if copied.len() == metadata.len() && copied_modified == modified && same_contents {
                return Ok(());
            }
            // Unlink first so read-only copies can be refreshed, and writing
            // a changed file cannot modify a hard link outside the copy.
            fs::remove_file(&destination).map_err(|error| format!("replace {}: {error}", destination.display()))?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("inspect {}: {error}", destination.display())),
    }
    fs::create_dir_all(destination.parent().expect("source file has a parent"))
        .map_err(|error| format!("create snapshot directory: {error}"))?;
    // Copy bytes, never hard-link manifests that cargo-hack will rewrite.
    fs::copy(&path, &destination).map_err(|error| format!("copy {}: {error}", path.display()))?;
    // The disposable copy must be writable for cargo-hack and timestamp
    // updates, even when the caller keeps its inputs read-only.
    let mut permissions = fs::metadata(&destination)
        .map_err(|error| format!("inspect copy {}: {error}", destination.display()))?
        .permissions();
    if permissions.readonly() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(permissions.mode() | 0o200);
        }
        #[cfg(not(unix))]
        {
            #[allow(
                clippy::permissions_set_readonly_false,
                reason = "non-Unix permissions have no Unix world-write bits"
            )]
            permissions.set_readonly(false);
        }
        fs::set_permissions(&destination, permissions)
            .map_err(|error| format!("make copy {} writable: {error}", destination.display()))?;
    }
    // Cargo compares source mtimes with its cached build. Refreshing a copy
    // must not make unchanged inputs appear newer than that build.
    fs::OpenOptions::new()
        .write(true)
        .open(&destination)
        .and_then(|file| file.set_modified(modified))
        .map_err(|error| format!("preserve modification time for {}: {error}", path.display()))?;
    Ok(())
}

fn claim_lane(caller: &Path, lanes: usize) -> Result<(Option<usize>, FileLock), String> {
    let open = |lane| {
        let path = lock_path(caller, lane);
        fs::create_dir_all(path.parent().expect("lock file has a parent"))
            .and_then(|()| {
                fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&path)
            })
            .map_err(|error| format!("lock {}: {error}", path.display()))
    };
    if lanes > 1 {
        for lane in 0..lanes {
            match FileLock::try_lock(open(Some(lane))?) {
                Ok(lock) => return Ok((Some(lane), lock)),
                Err(TryLockError::WouldBlock(_)) => {}
                Err(TryLockError::Error(error)) => {
                    return Err(format!("lock {}: {error}", lock_path(caller, Some(lane)).display()));
                }
            }
        }
    }
    // Outside run-steps all lanes can be busy; wait on lane 0 in that case.
    let lane = (lanes > 1).then_some(0);
    FileLock::lock(open(lane)?)
        .map(|lock| (lane, lock))
        .map_err(|error| format!("lock {}: {error}", lock_path(caller, lane).display()))
}

fn target_path(caller: &Path, lane: Option<usize>) -> PathBuf {
    caller.join(lane.map_or_else(|| TARGET_DIR.to_owned(), |lane| format!("{TARGET_DIR}-{lane}")))
}

fn lock_path(caller: &Path, lane: Option<usize>) -> PathBuf {
    match lane {
        Some(_) => target_path(caller, lane).with_extension("lock"),
        None => caller.join(LOCK_FILE),
    }
}

/// The one source copy path of a caller checkout lane.
fn source_path(temporary: &Path, caller: &Path, lane: Option<usize>) -> PathBuf {
    let digest = Sha256::digest(caller.as_os_str().as_encoded_bytes());
    let key = digest[..8].iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let suffix = lane.map_or_else(String::new, |lane| format!("-{lane}"));
    temporary.join(format!("{COPY_PREFIX}{key}{suffix}"))
}

/// Removes each source copy under `temporary` whose recorded checkout no
/// longer exists. A copy outlives its snapshot for its checkout's next one,
/// so once that checkout is gone, a removed worktree say, nothing else would
/// remove it. A copy without an owner record is still being created, and
/// stays, as does any copy whose checkout cannot be looked up.
fn remove_orphaned_copies(temporary: &Path) {
    let Ok(entries) = fs::read_dir(temporary) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(COPY_PREFIX) {
            continue;
        }
        let source = entry.path();
        let Some(owner) = fs::read(source.join(OWNER_FILE))
            .ok()
            .and_then(|owner| String::from_utf8(owner).ok())
        else {
            continue;
        };
        if matches!(Path::new(&owner).try_exists(), Ok(false))
            && let Err(error) = remove(&source)
        {
            eprintln!("remove orphaned source snapshot: {error}");
        }
    }
}

fn remove(source: &Path) -> Result<(), String> {
    let result = match fs::symlink_metadata(source) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(source),
        Ok(_) => fs::remove_file(source),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!(
            "remove disposable feature workspace {}: {error}",
            source.display()
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "../tests/cargo_hack/snapshot.rs"]
mod tests;
