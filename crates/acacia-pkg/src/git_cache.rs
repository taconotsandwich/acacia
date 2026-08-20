use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_paths::AcaciaPaths;

use crate::error::PkgError;

/// Build a `git` command pre-authorized to operate inside the bare clones this
/// cache owns. Without `-c safe.bareRepository=all`, a host or CI git config of
/// `safe.bareRepository=explicit` makes git refuse every command whose working
/// directory is a bare repo (exit 128), which is exactly how we drive these
/// clones (`fetch`, `tag`, `rev-parse`, `show`, `archive`).
pub(crate) fn git_in_bare(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "safe.bareRepository=all"]).current_dir(dir);
    cmd
}

/// Global bare-clone cache in the platform cache directory.
/// Directory names: `{package-name}-{hash(url)[0..8]}`.
pub struct GitCache {
    cache_dir: PathBuf,
}

impl GitCache {
    pub fn new() -> Result<Self, PkgError> {
        let cache_dir = AcaciaPaths::discover()?.package_git_cache_dir();
        std::fs::create_dir_all(&cache_dir)?;
        Ok(Self { cache_dir })
    }

    pub fn with_dir(cache_dir: PathBuf) -> Result<Self, PkgError> {
        std::fs::create_dir_all(&cache_dir)?;
        Ok(Self { cache_dir })
    }

    fn repo_dir(&self, name: &str, url: &str) -> PathBuf {
        let hash = simple_hash(url);
        self.cache_dir.join(format!("{name}-{hash}"))
    }

    /// Ensure a bare clone exists for the given package URL. Fetches if already present.
    pub fn ensure_cloned(&self, name: &str, url: &str) -> Result<PathBuf, PkgError> {
        let dir = self.repo_dir(name, url);
        if dir.exists() {
            let status = git_in_bare(&dir)
                .args(["fetch", "--tags", "--prune"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()?;
            if !status.success() {
                eprintln!(
                    "warning: git fetch failed for {name} at {}, continuing with cached data",
                    dir.display()
                );
            }
        } else {
            let status = Command::new("git")
                .args(["clone", "--bare", url, dir.to_str().unwrap_or("")])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()?;
            if !status.success() {
                return Err(PkgError::PackageNotFound(format!(
                    "git clone failed for {url}"
                )));
            }
        }
        Ok(dir)
    }

    /// List remote tags matching `v{semver}` pattern.
    pub fn list_tags(&self, name: &str, url: &str) -> Result<Vec<String>, PkgError> {
        let dir = self.ensure_cloned(name, url)?;
        let output = git_in_bare(&dir).args(["tag", "--list", "v*"]).output()?;
        if !output.status.success() {
            return Err(PkgError::PackageNotFound(format!(
                "git tag listing failed for {name}"
            )));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let tags: Vec<String> = stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect();
        Ok(tags)
    }

    /// Resolve a ref (tag, branch, or rev) to a full commit SHA.
    pub fn resolve_ref(&self, name: &str, url: &str, refspec: &str) -> Result<String, PkgError> {
        let dir = self.ensure_cloned(name, url)?;
        let output = git_in_bare(&dir).args(["rev-parse", refspec]).output()?;
        if !output.status.success() {
            return Err(PkgError::CommitNotFound {
                name: name.to_string(),
                commit: refspec.to_string(),
            });
        }
        let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(sha)
    }

    /// Read a file from the bare repo at a specific commit.
    pub fn read_file_at_commit(
        &self,
        name: &str,
        url: &str,
        commit: &str,
        file_path: &str,
    ) -> Result<String, PkgError> {
        let dir = self.ensure_cloned(name, url)?;
        let output = git_in_bare(&dir)
            .args(["show", &format!("{commit}:{file_path}")])
            .output()?;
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
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in s.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")[..8].to_string()
}

#[cfg(test)]
#[path = "tests/git_cache/mod.rs"]
mod tests;
