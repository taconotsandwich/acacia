use std::{
    env, fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

use acacia_engine_identity::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, capture};
use acacia_file_lock::FileLock;
use cargo_metadata::Metadata;
use sha2::{Digest, Sha256};

use super::lockfile::Lockfile;

// Feature coverage checks share this cache, one at a time per checkout under
// the snapshot lock. Ordinary Cargo steps never use it; only the source copy
// is disposable.
const TARGET_DIR: &str = "target/acacia-dev/feature-coverage";
const LOCK_FILE: &str = "target/acacia-dev/feature-coverage.lock";

pub(crate) struct SourceSnapshot {
    source: PathBuf,
    target: PathBuf,
    lockfile: Lockfile,
    identity: Option<String>,
    // Released after `drop` has removed the source copy.
    _lock: FileLock,
}

impl SourceSnapshot {
    pub(crate) fn prepare(
        root: &Path,
        mut run: impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Self, String> {
        // Cargo passes these paths to native build tools. Keep canonical
        // locations without Windows' verbatim prefix when ordinary paths work:
        // tools such as nasm-rs append forward slashes to their include paths.
        let caller = dunce::canonicalize(root).map_err(|error| error.to_string())?;
        let temporary = dunce::canonicalize(env::temp_dir())
            .map_err(|error| format!("resolve TMPDIR: {error}"))?;
        if temporary.starts_with(&caller) {
            return Err("disposable feature workspace must be outside caller sources; choose an external TMPDIR".to_owned());
        }
        let lockfile = Lockfile::read(root)?;
        // Cargo records a file that a crate reads from outside its package,
        // such as an `include!` of a workspace file, by its absolute path. A
        // new copy path per check would make every such crate dirty, so each
        // checkout keeps one path, and its checks take turns.
        let source = source_path(&temporary, &caller);
        let lock = caller.join(LOCK_FILE);
        let lock = fs::create_dir_all(lock.parent().expect("lock file has a parent"))
            .and_then(|()| {
                fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&lock)
            })
            .and_then(FileLock::lock)
            .map_err(|error| format!("lock {}: {error}", lock.display()))?;
        // A check that was killed leaves its copy behind.
        remove(&source)?;
        fs::create_dir(&source)
            .map_err(|error| format!("create disposable feature workspace: {error}"))?;
        let mut snapshot = Self {
            source,
            target: caller.join(TARGET_DIR),
            lockfile,
            identity: None,
            _lock: lock,
        };
        let paths = acacia_dev_support::git_source_files::enumerate(
            root,
            ["--", "."],
            "enumerate feature-check sources",
            "feature-check source path is not UTF-8",
            &mut run,
            Some,
        )?;
        for relative in paths {
            snapshot.copy_file(root, Path::new(&relative))?;
        }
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
            let identity = capture::from_source_with(root, &mut run)?;
            capture::write(&snapshot.source.join(ENGINE_IDENTITY_FILE), &identity)?;
            snapshot.identity = Some(
                serde_json::to_string(&identity)
                    .map_err(|error| format!("encode engine identity: {error}"))?,
            );
        }
        let mut metadata = Command::new("cargo");
        metadata.args(["metadata", "--no-deps", "--format-version", "1"]);
        snapshot.configure(&mut metadata);
        let output = run(&mut metadata)
            .map_err(|error| format!("inspect disposable feature workspace: {error}"))?;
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

    fn prepare_native_sources(
        &self,
        root: &Path,
        run: &mut impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<(), String> {
        let cache = root.join("vendor");
        if !self
            .source
            .join("crates/acacia-xatlas/Cargo.toml")
            .is_file()
        {
            return Ok(());
        }
        // Export pinned native inputs into this disposable source tree using
        // the canonical offline preparer; never share mutable source files.
        // acacia-acl builds against acl and rtm, acacia-xatlas against xatlas.
        let mut command = Command::new("cmake");
        command
            .args([
                "-DACACIA_VENDOR_OFFLINE=ON",
                "-DACACIA_VENDOR_SOURCES=acl;rtm;xatlas",
            ])
            .arg(format!("-DACACIA_VENDOR_CACHE_ROOT={}", cache.display()))
            .arg("-P")
            .arg(self.source.join(".config/vendor/sources.cmake"))
            .current_dir(&self.source);
        let output = run(&mut command)
            .map_err(|error| format!("prepare disposable native sources: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "prepare disposable native sources: {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(())
    }

    fn copy_file(&self, root: &Path, relative: &Path) -> Result<(), String> {
        let mut path = root.to_path_buf();
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Err(format!(
                    "source path is not repository-relative: {relative:?}"
                ));
            };
            path.push(name);
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(format!(
                        "feature snapshot refuses source symlink: {}",
                        path.display()
                    ));
                }
                // A tracked deletion is part of the caller's current source state.
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(format!("inspect {}: {error}", path.display())),
                Ok(_) => {}
            }
        }
        let destination = self.source.join(relative);
        fs::create_dir_all(destination.parent().expect("source file has a parent"))
            .map_err(|error| format!("create snapshot directory: {error}"))?;
        let modified = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map_err(|error| format!("read modification time for {}: {error}", path.display()))?;
        // Copy bytes, never hard-link manifests that cargo-hack will rewrite.
        fs::copy(&path, &destination)
            .map_err(|error| format!("copy {}: {error}", path.display()))?;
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
            fs::set_permissions(&destination, permissions).map_err(|error| {
                format!("make copy {} writable: {error}", destination.display())
            })?;
        }
        // Cargo compares source mtimes with its cached build. A new snapshot
        // must not make unchanged inputs appear newer than that build.
        fs::OpenOptions::new()
            .write(true)
            .open(&destination)
            .and_then(|file| file.set_modified(modified))
            .map_err(|error| {
                format!(
                    "preserve modification time for {}: {error}",
                    destination.display()
                )
            })?;
        Ok(())
    }

    fn validate_paths(&self, metadata: &Metadata) -> Result<(), String> {
        let source = self
            .source
            .canonicalize()
            .map_err(|error| error.to_string())?;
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

    pub(crate) fn close(self) -> Result<(), String> {
        remove(&self.source)
    }

    pub(crate) fn finish(self, succeeded: bool) -> Result<(), String> {
        if succeeded {
            Lockfile::read(&self.source)?.require_subset_of(&self.lockfile)?;
        }
        self.close()
    }
}

impl Drop for SourceSnapshot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.source);
    }
}

/// The one source copy path of a caller checkout.
fn source_path(temporary: &Path, caller: &Path) -> PathBuf {
    let digest = Sha256::digest(caller.as_os_str().as_encoded_bytes());
    let key = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    temporary.join(format!("acacia-feature-coverage-{key}"))
}

fn remove(source: &Path) -> Result<(), String> {
    match fs::remove_dir_all(source) {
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
