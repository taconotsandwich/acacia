use super::*;
use crate::manifest::PackageNameError;

mod control;

/// A full SHA that names no object in the fixture.
const MISSING_COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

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

fn refused_name(result: Result<impl std::fmt::Debug, PkgError>, name: &str) -> PackageNameError {
    match result {
        Err(PkgError::InvalidPackageName { name: refused, source }) if refused == name => source,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn remove_refuses_a_name_outside_the_packages_folder_and_keeps_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = Checkout::new(dir.path());
    let sibling = checkout.packages_dir().parent().unwrap().join("victim");
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(sibling.join(".acacia-commit"), MISSING_COMMIT).unwrap();
    let absolute = sibling.to_str().unwrap();

    for name in ["../victim", absolute] {
        assert_eq!(
            refused_name(checkout.remove(name), name),
            PackageNameError::InvalidCharacters
        );
        assert!(!checkout.verify(name, MISSING_COMMIT), "{name}");
    }
    assert_eq!(
        std::fs::read_to_string(sibling.join(".acacia-commit")).unwrap(),
        MISSING_COMMIT
    );
    assert!(
        !checkout.packages_dir().exists(),
        "a refused name takes no lock under the packages folder"
    );
}

#[test]
fn checkout_dir_refuses_names_that_are_not_one_plain_segment() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = Checkout::new(dir.path());
    for (name, cause) in [
        ("..", PackageNameError::LeadingDot),
        (".", PackageNameError::LeadingDot),
        (".locks", PackageNameError::LeadingDot),
        ("../x", PackageNameError::InvalidCharacters),
        ("/abs", PackageNameError::InvalidCharacters),
        ("", PackageNameError::Empty),
        ("NUL", PackageNameError::ReservedDeviceName),
    ] {
        assert_eq!(refused_name(checkout.checkout_dir(name), name), cause);
        assert_eq!(refused_name(checkout.lock_path(name), name), cause);
    }
    assert_eq!(
        checkout.checkout_dir("pixel-fx").unwrap(),
        checkout.packages_dir().join("pixel-fx")
    );
}

#[test]
fn checkout_refuses_a_bad_name_or_commit_before_running_git() {
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join("cache");
    let cache = GitCache::with_dir(cache_dir.clone()).unwrap();
    let checkout = Checkout::new(dir.path());

    assert_eq!(
        refused_name(checkout.checkout(&cache, "../x", "unused", MISSING_COMMIT), "../x"),
        PackageNameError::InvalidCharacters
    );
    let not_hex = format!("{}g", &MISSING_COMMIT[..39]);
    for commit in [
        "-x",
        "--output=x",
        "abc",
        "HEAD",
        &MISSING_COMMIT[..39],
        not_hex.as_str(),
    ] {
        let result = checkout.checkout(&cache, "test-pkg", "unused", commit);
        assert!(
            matches!(
                &result,
                Err(PkgError::InvalidCommit { name, commit: refused }) if name == "test-pkg" && refused == commit
            ),
            "{commit}: {result:?}"
        );
    }
    assert!(!cache_dir.exists(), "no clone was attempted");
    assert!(!checkout.packages_dir().exists(), "no lock or staging was made");
}
