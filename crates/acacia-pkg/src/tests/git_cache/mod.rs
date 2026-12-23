use super::*;

#[cfg(unix)]
mod control;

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
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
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

    let repo_dir = cache.ensure_cloned("test-pkg", bare.to_str().unwrap()).unwrap();
    assert!(repo_dir.exists());
    assert!(repo_dir.starts_with(&cache_dir));
}

#[test]
fn list_tags_returns_tags() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

    let tags = cache.list_tags("test-pkg", bare.to_str().unwrap()).unwrap();
    assert!(tags.iter().any(|i| i == "v1.0.0"));
    assert!(tags.iter().any(|i| i == "v1.1.0"));
}

#[test]
fn resolve_ref_returns_sha() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

    let sha = cache.resolve_ref("test-pkg", bare.to_str().unwrap(), "v1.0.0").unwrap();
    assert_eq!(sha.len(), 40);
    assert_eq!(
        cache.resolve_ref("test-pkg", bare.to_str().unwrap(), "HEAD").unwrap(),
        cache.resolve_ref("test-pkg", bare.to_str().unwrap(), "v1.1.0").unwrap()
    );
}

#[test]
fn resolve_ref_reads_a_ref_that_starts_with_a_dash_as_a_revision() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let output_option = format!("--output={}", dir.path().join("written").display());

    for refspec in ["--git-dir", "--all", output_option.as_str()] {
        let result = cache.resolve_ref("test-pkg", bare.to_str().unwrap(), refspec);
        assert!(
            matches!(&result, Err(PkgError::CommitNotFound { commit, .. }) if commit == refspec),
            "{refspec}: {result:?}"
        );
    }
}

#[test]
fn read_file_at_commit_refuses_a_commit_that_is_no_full_sha() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let url = bare.to_str().unwrap();
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let sha = cache.resolve_ref("test-pkg", url, "v1.0.0").unwrap();
    let before = entries(dir.path());
    let output_option = format!("--output={}", dir.path().join("written").display());

    for commit in ["v1.0.0", "HEAD", &sha[..12], output_option.as_str()] {
        let result = cache.read_file_at_commit("test-pkg", url, commit, "package.toml");
        assert!(
            matches!(&result, Err(PkgError::InvalidCommit { commit: refused, .. }) if refused == commit),
            "{commit}: {result:?}"
        );
    }
    assert_eq!(entries(dir.path()), before, "no git command wrote a file");
}

#[test]
fn read_file_at_commit() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();

    let sha = cache.resolve_ref("test-pkg", bare.to_str().unwrap(), "v1.0.0").unwrap();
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

/// A full SHA that names no object in the fixture.
const ABSENT_COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn entries(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

#[test]
fn every_method_refuses_a_name_that_leaves_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let url = bare.to_str().unwrap();
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let before = entries(dir.path());
    let absolute = dir.path().join("outside");
    for name in ["../outside", absolute.to_str().unwrap(), "..", ".hidden", "con"] {
        for result in [
            cache.ensure_cloned(name, url).map(drop),
            cache.list_tags(name, url).map(drop),
            cache.resolve_ref(name, url, "v1.0.0").map(drop),
            cache
                .read_file_at_commit(name, url, ABSENT_COMMIT, "package.toml")
                .map(drop),
        ] {
            assert!(
                matches!(&result, Err(PkgError::InvalidPackageName { name: refused, .. }) if refused == name),
                "{name}: {result:?}"
            );
        }
    }
    assert!(!cache.cache_dir().exists());
    assert_eq!(entries(dir.path()), before);
}
