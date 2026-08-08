use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::PkgError;
use crate::git_cache::{git_in_bare, GitCache};

/// Manages per-project read-only checkouts in `.acacia-packages/{name}/`.
pub struct Checkout {
    packages_dir: PathBuf,
}

impl Checkout {
    pub fn new(project_dir: &Path) -> Self {
        Self {
            packages_dir: project_dir.join(".acacia-packages"),
        }
    }

    /// Checkout a package at a specific commit. Creates the checkout directory
    /// and marks files read-only. Idempotent: skips if already at the right commit.
    pub fn checkout(
        &self,
        cache: &GitCache,
        name: &str,
        url: &str,
        commit: &str,
    ) -> Result<PathBuf, PkgError> {
        let checkout_dir = self.packages_dir.join(name);

        // Check if already at the right commit
        if checkout_dir.exists() {
            if self.verify_commit(&checkout_dir, commit) {
                return Ok(checkout_dir);
            }
            // Wrong commit -- remove and re-checkout
            self.remove(name)?;
        }

        std::fs::create_dir_all(&checkout_dir)?;

        // Ensure bare clone exists
        let bare_dir = cache.ensure_cloned(name, url)?;

        // Use git archive to extract files (avoids .git directory in checkout)
        let output = git_in_bare(&bare_dir)
            .args(["archive", commit])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()?;

        if !output.status.success() {
            std::fs::remove_dir_all(&checkout_dir)?;
            return Err(PkgError::CommitNotFound {
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }

        // Extract the tar archive
        let tar_status = Command::new("tar")
            .args(["xf", "-"])
            .stdin(std::process::Stdio::piped())
            .current_dir(&checkout_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write;
                if let Some(ref mut stdin) = child.stdin {
                    stdin.write_all(&output.stdout)?;
                }
                child.wait()
            })?;

        if !tar_status.success() {
            std::fs::remove_dir_all(&checkout_dir)?;
            return Err(PkgError::Io(std::io::Error::other(format!(
                "tar extraction failed for {name}"
            ))));
        }

        // Write the commit SHA so we can verify later
        std::fs::write(checkout_dir.join(".acacia-commit"), commit)?;

        // Mark files read-only
        self.mark_readonly(&checkout_dir)?;

        Ok(checkout_dir)
    }

    /// Verify that the checkout matches the expected commit SHA.
    pub fn verify(&self, name: &str, expected_commit: &str) -> bool {
        let checkout_dir = self.packages_dir.join(name);
        self.verify_commit(&checkout_dir, expected_commit)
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
        let checkout_dir = self.packages_dir.join(name);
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

    pub fn checkout_dir(&self, name: &str) -> PathBuf {
        self.packages_dir.join(name)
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
                perms.set_readonly(false);
            }
            std::fs::set_permissions(&path, perms)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_bare_fixture(dir: &Path) -> (PathBuf, String) {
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
"#,
        )
        .unwrap();
        std::fs::create_dir_all(work_dir.join("assets")).unwrap();
        std::fs::write(work_dir.join("assets/test.txt"), "hello").unwrap();

        run_git(&work_dir, &["add", "."]);
        run_git(&work_dir, &["commit", "-m", "initial"]);
        run_git(&work_dir, &["tag", "v1.0.0"]);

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

        let sha = run_git(&bare_dir, &["rev-parse", "v1.0.0"]);
        (bare_dir, sha)
    }

    fn run_git(dir: &Path, args: &[&str]) -> String {
        // The fixture runs `rev-parse` inside the bare clone; pre-authorize it
        // so a host `safe.bareRepository=explicit` config can't block setup.
        let output = Command::new("git")
            .args(["-c", "safe.bareRepository=all"])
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
    fn checkout_creates_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());

        let checkout_dir = checkout
            .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
            .unwrap();

        assert!(checkout_dir.exists());
        assert!(checkout_dir.join("package.toml").exists());
        assert!(checkout_dir.join("assets/test.txt").exists());
    }

    #[test]
    fn verify_passes_with_correct_sha() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());

        checkout
            .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
            .unwrap();

        assert!(checkout.verify("test-pkg", &sha));
    }

    #[test]
    fn verify_fails_with_wrong_sha() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());

        checkout
            .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
            .unwrap();

        assert!(!checkout.verify("test-pkg", "0000000000000000000000000000000000000000"));
    }

    #[test]
    fn checkout_files_are_readonly() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());

        let checkout_dir = checkout
            .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
            .unwrap();

        let metadata = std::fs::metadata(checkout_dir.join("package.toml")).unwrap();
        assert!(metadata.permissions().readonly());
    }

    #[test]
    fn idempotent_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());
        let url = bare.to_str().unwrap();

        let dir1 = checkout.checkout(&cache, "test-pkg", url, &sha).unwrap();
        let dir2 = checkout.checkout(&cache, "test-pkg", url, &sha).unwrap();
        assert_eq!(dir1, dir2);
    }

    #[test]
    fn remove_deletes_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, sha) = create_bare_fixture(dir.path());
        let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
        let checkout = Checkout::new(dir.path());

        let checkout_dir = checkout
            .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
            .unwrap();
        assert!(checkout_dir.exists());

        checkout.remove("test-pkg").unwrap();
        assert!(!checkout_dir.exists());
    }
}
