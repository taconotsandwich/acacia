use std::fs;

use super::{require_exact_bytes, require_package_lock_file};

#[test]
fn semantically_equivalent_manifest_rewrite_is_rejected() {
    let reviewed = b"[package]\nname = \"alpha\"\nversion = \"1.0.0\"\n";
    let rewritten = b"[package]\nversion = \"1.0.0\"\nname = \"alpha\"\n";

    let error = require_exact_bytes("package.toml", rewritten, reviewed)
        .expect_err("semantic equivalence must not replace exact source-byte identity");

    assert!(error.contains("reviewed source-commit bytes"), "{error}");
}

#[test]
fn commit_marker_requires_exact_bytes_without_whitespace_normalization() {
    let error = require_exact_bytes(
        ".acacia-commit",
        b"0123456789012345678901234567890123456789\n",
        b"0123456789012345678901234567890123456789",
    )
    .expect_err("newline-normalized commit marker must not qualify");

    assert!(error.contains(".acacia-commit"), "{error}");
}

#[test]
fn package_lock_must_be_one_empty_regular_file() {
    let root = tempfile::tempdir().unwrap();
    let lock = root.path().join("alpha.lock");
    fs::write(&lock, b"").unwrap();
    require_package_lock_file(&lock, "package lock").unwrap();

    fs::write(&lock, b"held").unwrap();
    let error = require_package_lock_file(&lock, "package lock").unwrap_err();
    assert!(error.contains("is not empty"), "{error}");

    let directory = root.path().join("beta.lock");
    fs::create_dir(&directory).unwrap();
    let error = require_package_lock_file(&directory, "package lock").unwrap_err();
    assert!(error.contains("is not one regular file"), "{error}");
}
