use super::*;

mod control;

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
