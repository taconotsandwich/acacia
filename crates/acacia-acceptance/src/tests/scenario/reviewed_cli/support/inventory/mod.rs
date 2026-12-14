use super::*;
use crate::executable_artifact::ContentDigest;

fn limits(depth: usize, entries: u64, bytes: u64) -> InventoryLimits {
    InventoryLimits {
        max_depth_below_root: depth,
        max_encountered_entries: entries,
        max_regular_file_bytes: bytes,
    }
}

#[test]
fn recorded_artifact_reader_rejects_same_length_digest_mismatch() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("runtime.js");
    fs::write(&path, b"actual").unwrap();
    let artifact = PlatformFileArtifact {
        path: "runtime.js".to_owned(),
        byte_length: 6,
        digest: ContentDigest::from_bytes(b"forged"),
    };

    let error = read_file(root.path(), &artifact).unwrap_err();
    assert!(error.contains("digest"), "{error}");
    assert!(error.contains("differs from recorded"), "{error}");
}

#[test]
fn inventory_rejects_depth_beyond_the_injected_root_relative_limit() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("one/two")).unwrap();
    fs::write(root.path().join("one/two/runtime.wasm"), b"wasm").unwrap();

    let error = capture_tree_with_limits(root.path(), root.path(), limits(1, 8, 32)).unwrap_err();
    assert!(error.contains("inventory depth 2 exceeds reviewed limit 1"), "{error}");
}

#[test]
fn inventory_counts_entries_before_per_directory_storage() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("first.js"), b"a").unwrap();
    fs::write(root.path().join("second.js"), b"b").unwrap();

    let error = capture_tree_with_limits(root.path(), root.path(), limits(1, 1, 32)).unwrap_err();
    assert!(
        error.contains("encountered 2 entries, exceeding reviewed limit 1"),
        "{error}"
    );
}

#[test]
fn inventory_rejects_aggregate_bytes_before_reading_the_over_limit_file() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("first.asset"), b"ab").unwrap();
    fs::write(root.path().join("second.asset"), b"cd").unwrap();

    let error = capture_tree_with_limits(root.path(), root.path(), limits(1, 8, 3)).unwrap_err();
    assert!(
        error.contains("regular-file bytes 4 exceed reviewed limit 3"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn inventory_rejects_a_symlink_as_the_requested_tree_root() {
    use std::os::unix::fs::symlink;

    let workspace = tempfile::tempdir().unwrap();
    let real = workspace.path().join("real");
    fs::create_dir(&real).unwrap();
    fs::write(real.join("runtime.wasm"), b"wasm").unwrap();
    let linked = workspace.path().join("linked");
    symlink(&real, &linked).unwrap();

    let error = capture_tree(workspace.path(), &linked).unwrap_err();

    assert!(error.contains("must be one real directory"), "{error}");
    assert!(error.contains("linked"), "{error}");
}

#[test]
fn inventory_budget_arithmetic_overflow_is_rejected_without_state_change() {
    let permissive = limits(usize::MAX, u64::MAX, u64::MAX);

    let mut entries = InventoryBudget {
        encountered_entries: u64::MAX,
        regular_file_bytes: 0,
    };
    let entry_error = entries.encounter_entry(permissive).unwrap_err();
    assert!(entry_error.contains("entry count arithmetic overflowed"));
    assert_eq!(entries.encountered_entries, u64::MAX);

    let mut bytes = InventoryBudget {
        encountered_entries: 0,
        regular_file_bytes: u64::MAX,
    };
    let byte_error = bytes.include_regular_file(1, permissive).unwrap_err();
    assert!(byte_error.contains("aggregate byte arithmetic overflowed"));
    assert_eq!(bytes.regular_file_bytes, u64::MAX);

    let depth_error = next_inventory_depth(usize::MAX).unwrap_err();
    assert!(depth_error.contains("depth arithmetic overflowed"));
}

#[test]
fn reviewed_inventory_limits_retain_multi_gib_regular_file_budget() {
    let mut budget = InventoryBudget::default();
    budget
        .include_regular_file(1_073_741_833, REVIEWED_INVENTORY_LIMITS)
        .unwrap();
    assert_eq!(REVIEWED_INVENTORY_LIMITS.max_regular_file_bytes, 8 * 1024 * 1024 * 1024);
}
