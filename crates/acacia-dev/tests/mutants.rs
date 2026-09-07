#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn repository() -> tempfile::TempDir {
    let root = tempfile::Builder::new()
        .prefix("mutation workspace ")
        .tempdir()
        .unwrap();
    fs::write(root.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(root.path().join("source file.rs"), "fn original() {}\n").unwrap();
    git(root.path(), &["init", "--initial-branch=main"]);
    git(root.path(), &["add", "."]);
    git(
        root.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "fixture",
        ],
    );
    root
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
        .current_dir(root)
        .arg("mutants")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn default_diff_skips_a_clean_tree_and_rejects_an_unknown_base() {
    let root = repository();
    let output = run(root.path(), &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "No changes to test.\n"
    );

    let output = run(root.path(), &["--base", "missing-branch"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("git merge-base failed"));
}

#[test]
fn diff_passes_uncommitted_changes_to_cargo_and_cleans_up_after_failure() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let bin = root.path().join("tools");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("cargo-mutants"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(bin.join("cargo"), "#!/bin/sh\n[ \"$1\" = mutants ] || exit 90\n[ \"$2\" = --in-diff ] || exit 91\nprintf '%s' \"$3\" > diff-path\n/bin/cat \"$3\" > received.diff\nexit 7\n").unwrap();
    for name in ["cargo", "cargo-mutants"] {
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev"))
        .current_dir(root.path())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .args(["mutants", "--base", "HEAD"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cargo mutants failed"));
    let diff = fs::read_to_string(root.path().join("received.diff")).unwrap();
    assert!(diff.contains("source file.rs"));
    assert!(diff.contains("+fn changed() {}"));
    let path = fs::read_to_string(root.path().join("diff-path")).unwrap();
    assert!(
        !Path::new(&path).exists(),
        "temporary diff survived command failure"
    );
}

#[test]
fn base_is_rejected_for_scopes_that_would_ignore_it() {
    let root = tempfile::tempdir().unwrap();
    for scope in ["render", "sweep"] {
        let output = run(root.path(), &[scope, "--base", "main"]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--base is only valid"));
    }
}
