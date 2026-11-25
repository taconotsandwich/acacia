use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn create_package_fixture(dir: &Path) -> PathBuf {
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

    run_git(&work_dir, &["add", "."]);
    run_git(&work_dir, &["commit", "-m", "v1.0.0"]);
    run_git(&work_dir, &["tag", "v1.0.0"]);

    std::fs::write(
        work_dir.join("package.toml"),
        r#"[package]
name = "test-pkg"
version = "1.5.0"

[engine]
acacia = ">=0.1.0"
"#,
    )
    .unwrap();
    run_git(&work_dir, &["add", "."]);
    run_git(&work_dir, &["commit", "-m", "v1.5.0"]);
    run_git(&work_dir, &["tag", "v1.5.0"]);

    std::fs::write(
        work_dir.join("package.toml"),
        r#"[package]
name = "test-pkg"
version = "1.9.0"

[engine]
acacia = ">=0.2.0"
"#,
    )
    .unwrap();
    run_git(&work_dir, &["add", "."]);
    run_git(&work_dir, &["commit", "-m", "v1.9.0"]);
    run_git(&work_dir, &["tag", "v1.9.0"]);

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
fn selects_highest_version_in_range() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_package_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let provider = GitVersionProvider::new(&cache);

    let dep = PackageDependency::GitTag {
        git: bare.to_str().unwrap().to_string(),
        tag: "v1.0.0".to_string(),
    };

    let versions = provider.available_versions("test-pkg", &dep).unwrap();
    assert_eq!(versions.len(), 3);

    let mut sorted: Vec<_> = versions.iter().collect();
    sorted.sort_by(|a, b| b.version.cmp(&a.version));
    assert_eq!(sorted[0].version, Version::new(1, 9, 0));
}

#[test]
fn engine_constraint_returned() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_package_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let provider = GitVersionProvider::new(&cache);

    let dep = PackageDependency::GitTag {
        git: bare.to_str().unwrap().to_string(),
        tag: "v1.0.0".to_string(),
    };

    let constraint = provider
        .engine_constraint("test-pkg", &dep, &Version::new(1, 0, 0))
        .unwrap();
    assert_eq!(constraint.as_deref(), Some(">=0.1.0"));
}
