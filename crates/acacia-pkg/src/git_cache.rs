use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_paths::AcaciaPaths;

use crate::control::PackageControl;
use crate::error::PkgError;
use crate::lockfile::is_full_commit_sha;
use crate::manifest::require_package_name;

/// Build a `git` command pre-authorized to operate inside the bare clones this
/// cache owns. Without `-c safe.bareRepository=all`, a host or CI git config of
/// `safe.bareRepository=explicit` makes git refuse every command whose working
/// directory is a bare repo (exit 128), which is exactly how we drive these
/// clones (`fetch`, `tag`, `rev-parse`, `show`, `archive`). An inherited
/// `GIT_DIR`, `GIT_WORK_TREE` or `GIT_INDEX_FILE` would point them at another
/// repository instead of the clone in `dir`, so they are cleared.
pub(crate) fn git_in_bare(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "safe.bareRepository=all"])
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    cmd
}

/// Global bare-clone cache in the platform cache directory.
/// Directory names: `{package-name}-{hash(url)[0..8]}`.
pub struct GitCache {
    cache_dir: PathBuf,
    pub(crate) control: PackageControl,
}

impl GitCache {
    pub fn new() -> Result<Self, PkgError> {
        let cache_dir = AcaciaPaths::discover()?.package_git_cache_dir();
        Self::with_dir(cache_dir)
    }

    pub fn with_dir(cache_dir: PathBuf) -> Result<Self, PkgError> {
        Ok(Self {
            cache_dir,
            control: PackageControl::default(),
        })
    }

    pub fn with_control(mut self, control: PackageControl) -> Self {
        self.control = control;
        self
    }

    fn repo_dir(&self, name: &str, url: &str) -> Result<PathBuf, PkgError> {
        require_package_name(name)?;
        let hash = simple_hash(url);
        Ok(self.cache_dir.join(format!("{name}-{hash}")))
    }

    /// Ensure a bare clone exists for the given package URL. Fetches if already present.
    /// Refuses a name `validate_package_name` refuses, as every method that
    /// reaches a clone through it does, so no clone lands outside the cache.
    pub fn ensure_cloned(&self, name: &str, url: &str) -> Result<PathBuf, PkgError> {
        let dir = self.repo_dir(name, url)?;
        let _lock = self.control.lock(&dir.with_extension("lock"))?;
        if dir.exists() {
            let output = self.control.run(
                git_in_bare(&dir).args(["fetch", "--tags", "--prune"]),
                "fetch package cache",
            )?;
            if !output.status.success() {
                eprintln!(
                    "warning: git fetch failed for {name} at {}, continuing with cached data",
                    dir.display()
                );
            }
        } else {
            let staging = tempfile::tempdir_in(&self.cache_dir)?;
            let cloned = staging.path().join("repository");
            let output = self.control.run(
                Command::new("git").args(["clone", "--bare", "--", url]).arg(&cloned),
                "clone package cache",
            )?;
            if !output.status.success() {
                return Err(PkgError::PackageNotFound(format!("git clone failed for {url}")));
            }
            self.control.check()?;
            std::fs::rename(cloned, &dir)?;
        }
        Ok(dir)
    }

    /// List remote tags matching `v{semver}` pattern.
    pub fn list_tags(&self, name: &str, url: &str) -> Result<Vec<String>, PkgError> {
        let dir = self.ensure_cloned(name, url)?;
        let output = self
            .control
            .run(git_in_bare(&dir).args(["tag", "--list", "v*"]), "list package tags")?;
        if !output.status.success() {
            return Err(PkgError::PackageNotFound(format!("git tag listing failed for {name}")));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let tags: Vec<String> = stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect();
        Ok(tags)
    }

    /// Resolve a ref (tag, branch, or rev) to a full commit SHA. The ref
    /// comes from a manifest or the registry: after `--end-of-options` git
    /// reads one that starts with `-` as a revision, never as an option, and
    /// `--verify` prints only the object name of exactly one revision.
    pub fn resolve_ref(&self, name: &str, url: &str, refspec: &str) -> Result<String, PkgError> {
        let dir = self.ensure_cloned(name, url)?;
        let output = self.control.run(
            git_in_bare(&dir).args(["rev-parse", "--verify", "--end-of-options", refspec]),
            "resolve package revision",
        )?;
        if !output.status.success() {
            return Err(PkgError::CommitNotFound {
                name: name.to_string(),
                commit: refspec.to_string(),
            });
        }
        let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(sha)
    }

    /// Read a file from the bare repo at a specific commit. The commit
    /// reaches `git show` as a revision, so only a full SHA is accepted.
    pub fn read_file_at_commit(
        &self,
        name: &str,
        url: &str,
        commit: &str,
        file_path: &str,
    ) -> Result<String, PkgError> {
        if !is_full_commit_sha(commit) {
            return Err(PkgError::InvalidCommit {
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }
        let dir = self.ensure_cloned(name, url)?;
        let output = self.control.run(
            git_in_bare(&dir).args(["show", &format!("{commit}:{file_path}")]),
            "read package manifest",
        )?;
        if !output.status.success() {
            return Err(PkgError::CommitNotFound {
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }
}

fn simple_hash(s: &str) -> String {
    format!("{:016x}", acacia_core::fnv1a64(s.as_bytes()))[..8].to_string()
}

#[cfg(test)]
#[path = "tests/git_cache/mod.rs"]
mod tests;
