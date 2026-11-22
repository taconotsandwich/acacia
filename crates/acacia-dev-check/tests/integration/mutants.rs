use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

fn repository() -> tempfile::TempDir {
    let root = tempfile::Builder::new()
        .prefix("mutation workspace ")
        .tempdir()
        .unwrap();
    fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = 'mutation-diff-fixture'\nversion = '0.1.0'\nedition = '2021'\n[lib]\npath = 'source file.rs'\n[workspace]\n",
    )
    .unwrap();
    fs::write(root.path().join("source file.rs"), "fn original() {}\n").unwrap();
    let output = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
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
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .current_dir(root)
        .arg("mutants")
        .args(args)
        .output()
        .unwrap()
}

#[track_caller]
fn assert_failed_with(context: &str, output: &Output, message: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{context} succeeded: {stderr}");
    assert!(
        stderr.contains(message),
        "{context}: expected {message:?} in: {stderr}"
    );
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
    assert_failed_with("unknown base", &output, "git merge-base failed");
}

#[test]
fn diff_passes_uncommitted_changes_to_cargo_and_cleans_up_after_failure() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let bin = root.path().join("tools");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("cargo-mutants"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(
        bin.join("cargo"),
        r#"#!/bin/sh
if [ "$1" = metadata ]; then exec "$MUTATION_TEST_CARGO" "$@"; fi
[ "$1" = mutants ] || exit 90
shift
[ "$1" = --in-place ] || exit 91
while [ "$#" -gt 0 ]; do
    if [ "$1" = --in-diff ]; then
        printf '%s' "$2" > "$MUTATION_TEST_OUTPUT/diff-path"
        /bin/cat "$2" > "$MUTATION_TEST_OUTPUT/received.diff"
        pwd -P > "$MUTATION_TEST_OUTPUT/source-path"
        exit 7
    fi
    shift
done
exit 92
"#,
    )
    .unwrap();
    for name in ["cargo", "cargo-mutants"] {
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let output = Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .current_dir(root.path())
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("MUTATION_TEST_CARGO", env!("CARGO"))
        .env("MUTATION_TEST_OUTPUT", root.path())
        .args(["mutants", "--base", "HEAD"])
        .output()
        .unwrap();
    assert_failed_with("failing cargo mutants", &output, "cargo mutants failed");
    let copied = fs::read_to_string(root.path().join("source-path")).unwrap();
    assert_ne!(Path::new(copied.trim()), root.path());
    assert!(
        !Path::new(copied.trim()).exists(),
        "mutation source survived command failure"
    );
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
        assert_failed_with(scope, &output, "--base is only valid");
    }
}
