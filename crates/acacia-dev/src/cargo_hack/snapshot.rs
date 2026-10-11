use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

use acacia_engine_identity::{capture, ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE};
use cargo_metadata::Metadata;

use super::lockfile::Lockfile;

// The verifier's exclusive FeatureCoverage resource owns this cache. Ordinary
// Cargo steps never use it; only the independent source copy is disposable.
pub(crate) const TARGET_DIR: &str = "target/acacia-dev/feature-coverage";

pub(crate) struct SourceSnapshot {
    directory: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
    lockfile: Lockfile,
    identity: Option<String>,
}

impl SourceSnapshot {
    pub(crate) fn prepare(
        root: &Path,
        mut run: impl FnMut(&mut Command) -> io::Result<Output>,
    ) -> Result<Self, String> {
        let directory = tempfile::Builder::new()
            .prefix("acacia-feature-coverage-")
            .tempdir()
            .map_err(|error| format!("create disposable feature workspace: {error}"))?;
        let caller = root.canonicalize().map_err(|error| error.to_string())?;
        let temporary = directory
            .path()
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if temporary.starts_with(&caller) {
            return Err("disposable feature workspace must be outside caller sources; choose an external TMPDIR".to_owned());
        }
        let source = directory.path().join("source");
        fs::create_dir(&source).map_err(|error| error.to_string())?;
        let mut snapshot = Self {
            directory,
            source,
            target: caller.join(TARGET_DIR),
            lockfile: Lockfile::read(root)?,
            identity: None,
        };
        let paths = crate::git_source_files::enumerate(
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
        // Export the caller's Git identity before Cargo sees sources without
        // .git. Generic fixture workspaces have no engine identity package.
        // Without .git the identity build script would watch this snapshot's
        // stamp, a new path for every check, and rerun with all its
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
        // Cargo compares source mtimes with its cached build. A new snapshot
        // must not make unchanged inputs appear newer than that build.
        fs::File::open(&destination)
            .and_then(|file| file.set_modified(modified))
            .map_err(|error| {
                format!("preserve modification time for {}: {error}", path.display())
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
        command
            .current_dir(&self.source)
            .env_remove("CARGO_PKG_NAME")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove(ENGINE_IDENTITY_ENV)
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
        self.directory
            .close()
            .map_err(|error| format!("remove disposable feature workspace: {error}"))
    }

    pub(crate) fn finish(self, succeeded: bool) -> Result<(), String> {
        if succeeded {
            Lockfile::read(&self.source)?.require_subset_of(&self.lockfile)?;
        }
        self.close()
    }
}

#[cfg(test)]
#[path = "../tests/cargo_hack/snapshot.rs"]
mod tests;
