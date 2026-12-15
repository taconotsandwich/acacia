use std::fs;

use super::*;

#[test]
fn resolves_named_slot_layout() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("prefix");
    let expected_prefix = fs::canonicalize(temp.path()).unwrap().join("prefix");
    let layout = BundleLayout::resolve(Some(&prefix), None).unwrap();
    let slot = layout.slot(&BundleId::parse("nightly").unwrap());

    assert_eq!(layout.prefix, expected_prefix);
    assert_eq!(layout.bundles_root, expected_prefix.join("share/acacia/dev-bundles"));
    assert_eq!(layout.active_path, layout.bundles_root.join("active.json"));
    assert_eq!(slot.slot_dir, layout.bundles_root.join("nightly"));
    assert_eq!(slot.payload_dir, slot.slot_dir.join("payload"));
    assert_eq!(slot.receipt_path, slot.slot_dir.join("receipt.json"));
}

#[cfg(unix)]
#[test]
fn symlinked_prefix_resolves_to_its_canonical_location() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    let alias = temp.path().join("alias");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &alias).unwrap();

    let layout = BundleLayout::resolve(Some(&alias), None).unwrap();

    assert_eq!(layout.prefix, fs::canonicalize(real).unwrap());
}

#[test]
fn named_bundle_lock_reports_inspect_error_when_lock_parent_is_a_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let not_a_dir = temp.path().join("file-parent");
    fs::write(&not_a_dir, b"file").unwrap();
    layout.lock_path = not_a_dir.join(BUNDLE_LOCK_FILE);

    let error = NamedBundleLock::acquire(&layout).unwrap_err();
    assert!(
        matches!(
            error,
            InstallError::Io {
                action: "inspect lock",
                ref path,
                ..
            } if *path == layout.lock_path
        ),
        "{error}"
    );
}

#[test]
fn named_bundle_lock_rejects_directory_at_lock_path() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    fs::create_dir_all(&layout.lock_path).unwrap();

    let error = NamedBundleLock::acquire(&layout).unwrap_err();
    assert!(
        matches!(
            error,
            InstallError::InvalidPathKind {
                reason: "development bundle lock is not a regular file",
                ref path,
            } if *path == layout.lock_path
        ),
        "{error}"
    );
}

#[test]
fn canonicalize_available_path_pops_resolved_and_unresolved_parents() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    fs::create_dir(&real).unwrap();
    let expected = fs::canonicalize(&real).unwrap().join("prefix");

    let via_resolved = real.join("../real/prefix");
    assert_eq!(
        canonicalize_available_path(&via_resolved, "--prefix").unwrap(),
        expected
    );
    assert_eq!(
        BundleLayout::resolve(Some(&via_resolved), None).unwrap().prefix,
        expected
    );

    let via_unresolved = real.join("missing/../prefix");
    assert_eq!(
        canonicalize_available_path(&via_unresolved, "--prefix").unwrap(),
        expected
    );
}
