use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::PkgError;
use crate::git_cache::{GitCache, git_in_bare};
use crate::lockfile::is_full_commit_sha;
use crate::manifest::require_package_name;

/// Manages per-project read-only checkouts in `caches/packages/{name}/`.
/// Every method that takes a name refuses one `validate_package_name`
/// refuses, so no path it builds leaves the packages folder.
pub struct Checkout {
    packages_dir: PathBuf,
}

impl Checkout {
    pub fn new(project_dir: &Path) -> Self {
        Self {
            packages_dir: acacia_paths::project_packages_dir(project_dir),
        }
    }

    /// Checkout a package at a specific commit. Creates the checkout directory
    /// and marks files read-only. Idempotent: skips if already at the right commit.
    /// The commit must be a full SHA, as `packages.lock` holds it, since it
    /// reaches `git archive` as a revision.
    pub fn checkout(&self, cache: &GitCache, name: &str, url: &str, commit: &str) -> Result<PathBuf, PkgError> {
        let checkout_dir = self.checkout_dir(name)?;
        if !is_full_commit_sha(commit) {
            return Err(PkgError::InvalidCommit {
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }
        let _lock = cache.control.lock(&self.lock_path(name)?)?;
        if self.verify_commit(&checkout_dir, commit) {
            return Ok(checkout_dir);
        }
        let staging = tempfile::tempdir_in(&self.packages_dir)?;
        let prepared = self.prepare(cache, name, url, commit, staging.path());
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return finish_staging(Err(error), staging),
        };
        if let Err(error) = cache.control.check() {
            return finish_staging(Err(error), staging);
        }
        let previous = staging.path().join("previous");
        if checkout_dir.exists()
            && let Err(error) = std::fs::rename(&checkout_dir, &previous)
        {
            return finish_staging(Err(error.into()), staging);
        }
        if let Err(error) = std::fs::rename(prepared, &checkout_dir) {
            if previous.exists()
                && let Err(rollback) = std::fs::rename(&previous, &checkout_dir)
            {
                let recovery = staging.keep();
                return Err(PkgError::IO(std::io::Error::other(format!(
                    "publish package: {error}; restore previous checkout: {rollback}; previous package retained at {}",
                    recovery.join("previous").display(),
                ))));
            }
            return finish_staging(Err(error.into()), staging);
        }
        finish_staging(Ok(checkout_dir), staging)
    }

    fn lock_path(&self, name: &str) -> Result<PathBuf, PkgError> {
        require_package_name(name)?;
        Ok(self.packages_dir.join(".locks").join(format!("{name}.lock")))
    }

    fn prepare(
        &self,
        cache: &GitCache,
        name: &str,
        url: &str,
        commit: &str,
        staging: &Path,
    ) -> Result<PathBuf, PkgError> {
        let bare_dir = cache.ensure_cloned(name, url)?;
        let archive = staging.join("package.tar");
        let output = cache.control.run(
            git_in_bare(&bare_dir)
                .args(["archive", "--format=tar", "-o"])
                .arg(&archive)
                .arg(commit),
            "archive package checkout",
        )?;
        if !output.status.success() {
            return Err(PkgError::CommitNotFound {
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }
        let content = staging.join("content");
        std::fs::create_dir(&content)?;
        let output = cache.control.run(
            Command::new("tar").arg("xf").arg(&archive).current_dir(&content),
            "extract package checkout",
        )?;
        if !output.status.success() {
            return Err(PkgError::IO(std::io::Error::other(format!(
                "tar extraction failed for {name}: {}",
                String::from_utf8_lossy(&output.stderr),
            ))));
        }
        std::fs::write(content.join(".acacia-commit"), commit)?;
        self.mark_readonly(&content)?;
        Ok(content)
    }

    /// Verify that the checkout matches the expected commit SHA. A name
    /// `validate_package_name` refuses has no checkout.
    pub fn verify(&self, name: &str, expected_commit: &str) -> bool {
        self.checkout_dir(name)
            .is_ok_and(|checkout_dir| self.verify_commit(&checkout_dir, expected_commit))
    }

    fn verify_commit(&self, checkout_dir: &Path, expected_commit: &str) -> bool {
        let commit_file = checkout_dir.join(".acacia-commit");
        if let Ok(content) = std::fs::read_to_string(&commit_file) {
            content.trim() == expected_commit
        } else {
            false
        }
    }

    /// Remove a package checkout.
    pub fn remove(&self, name: &str) -> Result<(), PkgError> {
        let checkout_dir = self.checkout_dir(name)?;
        let _lock = crate::control::PackageControl::default().lock(&self.lock_path(name)?)?;
        if checkout_dir.exists() {
            // Need to make files writable before we can delete them
            make_writable_recursive(&checkout_dir)?;
            std::fs::remove_dir_all(&checkout_dir)?;
        }
        Ok(())
    }

    fn mark_readonly(&self, dir: &Path) -> Result<(), PkgError> {
        mark_readonly_recursive(dir)?;
        Ok(())
    }

    pub fn packages_dir(&self) -> &Path {
        &self.packages_dir
    }

    pub fn checkout_dir(&self, name: &str) -> Result<PathBuf, PkgError> {
        require_package_name(name)?;
        Ok(self.packages_dir.join(name))
    }
}

fn finish_staging<T>(result: Result<T, PkgError>, staging: tempfile::TempDir) -> Result<T, PkgError> {
    let cleanup = make_writable_recursive(staging.path()).and_then(|()| staging.close());
    match (result, cleanup) {
        (result, Ok(())) => result,
        (Err(PkgError::Process(mut error)), Err(cleanup)) => {
            error.cleanup_complete = false;
            error
                .stderr
                .extend_from_slice(format!("\npackage staging cleanup: {cleanup}").as_bytes());
            Err(PkgError::Process(error))
        }
        (Err(error), Err(cleanup)) => Err(PkgError::IO(std::io::Error::other(format!(
            "{error}; package staging cleanup: {cleanup}",
        )))),
        (Ok(_), Err(cleanup)) => Err(cleanup.into()),
    }
}

fn mark_readonly_recursive(dir: &Path) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            mark_readonly_recursive(&path)?;
        } else if file_type.is_symlink() {
            continue;
        } else {
            let metadata = std::fs::metadata(&path)?;
            let mut perms = metadata.permissions();
            perms.set_readonly(true);
            std::fs::set_permissions(&path, perms)?;
        }
    }
    Ok(())
}

fn make_writable_recursive(dir: &Path) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            make_writable_recursive(&path)?;
        } else if file_type.is_symlink() {
            continue;
        } else {
            let metadata = std::fs::metadata(&path)?;
            let mut perms = metadata.permissions();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                perms.set_mode(perms.mode() | 0o200);
            }
            #[cfg(not(unix))]
            {
                #[allow(
                    clippy::permissions_set_readonly_false,
                    reason = "non-Unix permissions have no Unix world-write bits"
                )]
                perms.set_readonly(false);
            }
            std::fs::set_permissions(&path, perms)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/checkout/mod.rs"]
mod tests;
