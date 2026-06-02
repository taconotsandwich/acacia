use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Global bare-clone cache at `~/.acacia/packages/git/`.
/// Directory names: `{package-name}-{hash(url)[0..8]}`.
pub struct GitCache {
    cache_dir: PathBuf,
}

impl GitCache {
    pub fn new() -> Result<Self, PkgError> {
        let home = dirs::home_dir().ok_or_else(|| {
            PkgError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "could not determine home directory",
            ))
        })?;
        let cache_dir = home.join(".acacia/packages/git");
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
        let output = git_in_bare(&dir)
            .args(["tag", "--list", "v*"])
            .output()?;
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
        let output = git_in_bare(&dir)
            .args(["rev-parse", refspec])
            .output()?;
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
mod tests {
    use super::*;

    fn create_bare_fixture(dir: &Path) -> PathBuf {
        let work_dir = dir.join("work-repo");
        std::fs::create_dir_all(&work_dir).unwrap();

        run_git(&work_dir, &["init"]);
        run_git(&work_dir, &["config", "user.email", "test@test.com"]);
        run_git(&work_dir, &["config", "user.name", "Test"]);

        std::fs::write(
            work_dir.join("package.toml"),
            r#"[package]
name = "test-pkg"
version = "1.0.0"

[engine]
acacia = ">=0.1.0"
"#,
        )
        .unwrap();
        std::fs::create_dir_all(work_dir.join("assets")).unwrap();
        std::fs::write(work_dir.join("assets/test.txt"), "hello").unwrap();

        run_git(&work_dir, &["add", "."]);
        run_git(&work_dir, &["commit", "-m", "initial"]);
        run_git(&work_dir, &["tag", "v1.0.0"]);

        std::fs::write(
            work_dir.join("package.toml"),
            r#"[package]
name = "test-pkg"
version = "1.1.0"

[engine]
acacia = ">=0.1.0"
"#,
        )
        .unwrap();
        run_git(&work_dir, &["add", "."]);
        run_git(&work_dir, &["commit", "-m", "bump version"]);
        run_git(&work_dir, &["tag", "v1.1.0"]);

        let bare_dir = dir.join("bare-repo.git");
        run_git(
            dir,
            &[
                "clone",
                "--bare",
                work_dir.to_str().unwrap(),
                bare_dir.to_str().unwrap(),
            ],
        );

        bare_dir
    }

    fn run_git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git command failed");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    #[test]
    fn ensure_cloned_with_local_bare_repo() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache_dir = dir.path().join("cache");
        let cache = GitCache::with_dir(cache_dir.clone()).unwrap();

        let repo_dir = cache
            .ensure_cloned("test-pkg", bare.to_str().unwrap())
            .unwrap();
        assert!(repo_dir.exists());
        assert!(repo_dir.starts_with(&cache_dir));
    }

    #[test]
    fn list_tags_returns_tags() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

        let tags = cache.list_tags("test-pkg", bare.to_str().unwrap()).unwrap();
        assert!(tags.contains(&"v1.0.0".to_string()));
        assert!(tags.contains(&"v1.1.0".to_string()));
    }

    #[test]
    fn resolve_ref_returns_sha() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

        let sha = cache
            .resolve_ref("test-pkg", bare.to_str().unwrap(), "v1.0.0")
            .unwrap();
        assert_eq!(sha.len(), 40);
    }

    #[test]
    fn read_file_at_commit() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

        let sha = cache
            .resolve_ref("test-pkg", bare.to_str().unwrap(), "v1.0.0")
            .unwrap();
        let content = cache
            .read_file_at_commit("test-pkg", bare.to_str().unwrap(), &sha, "package.toml")
            .unwrap();
        assert!(content.contains("name = \"test-pkg\""));
        assert!(content.contains("version = \"1.0.0\""));
    }

    #[test]
    fn idempotent_clone() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let url = bare.to_str().unwrap();

        let dir1 = cache.ensure_cloned("test-pkg", url).unwrap();
        let dir2 = cache.ensure_cloned("test-pkg", url).unwrap();
        assert_eq!(dir1, dir2);
    }

    #[test]
    fn resolve_nonexistent_ref_fails() {
        let dir = tempfile::tempdir().unwrap();
        let bare = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

        let result = cache.resolve_ref("test-pkg", bare.to_str().unwrap(), "nonexistent-ref");
        assert!(result.is_err());
    }
}
