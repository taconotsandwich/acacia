use std::{fs, path::Path, process::Command};

use acacia_engine_identity::{EngineBuildIdentity, capture};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// Makes `root` a committed engine checkout with a sample and an ignored
/// `vendor/`, and returns its identity.
pub(crate) fn engine_checkout(root: &Path) -> EngineBuildIdentity {
    git(root, &["init", "--ref-format=files"]);
    git(root, &["config", "user.name", "Bundle staging test"]);
    git(root, &["config", "user.email", "bundle@example.invalid"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    fs::write(root.join(".gitignore"), "target/\nvendor/\n").unwrap();
    fs::create_dir_all(root.join("crates/acacia-engine-identity")).unwrap();
    fs::write(
        root.join("crates/acacia-engine-identity/Cargo.toml"),
        "[package]\nname = \"acacia-engine-identity\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("samples/sample-minimal")).unwrap();
    fs::write(root.join("samples/sample-minimal/acacia.toml"), "sample\n").unwrap();
    fs::create_dir_all(root.join("vendor/acl")).unwrap();
    fs::write(root.join("vendor/acl/version.h"), "vendor\n").unwrap();
    git(root, &["add", ".gitignore", "crates", "samples"]);
    git(root, &["commit", "-m", "engine"]);
    capture::from_source(root).unwrap()
}
