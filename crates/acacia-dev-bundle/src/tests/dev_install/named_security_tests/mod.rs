#![cfg(unix)]

use std::{fs, path::Path};

use crate::InstallError;

use super::{
    InstallPlatform, activation::activate_bundle, bundle_id::BundleId, inventory::bundle_inventory,
    layout::BundleLayout, metadata::read_active, slot_install::install_bundle_slot,
    slot_uninstall::uninstall_bundle_slot,
};

fn stage(root: &Path) -> std::path::PathBuf {
    let stage = root.join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    fs::write(stage.join("bin/acacia"), b"cli").unwrap();
    stage
}

#[test]
fn named_lock_and_storage_roots_reject_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    fs::create_dir_all(&layout.tree_root).unwrap();
    let foreign_lock = temp.path().join("foreign-lock");
    fs::write(&foreign_lock, b"keep").unwrap();
    std::os::unix::fs::symlink(&foreign_lock, &layout.lock_path).unwrap();

    let lock_error = bundle_inventory(&layout, temp.path()).unwrap_err();

    assert!(
        matches!(
            lock_error,
            InstallError::InvalidPathKind {
                reason: "development bundle lock is not a regular file",
                ref path,
            } if *path == layout.lock_path
        ),
        "{lock_error}"
    );
    assert_eq!(fs::read(&foreign_lock).unwrap(), b"keep");

    fs::remove_file(&layout.lock_path).unwrap();
    let foreign_root = temp.path().join("foreign-root");
    fs::create_dir(&foreign_root).unwrap();
    std::os::unix::fs::symlink(&foreign_root, &layout.bundles_root).unwrap();

    let root_error = bundle_inventory(&layout, temp.path()).unwrap_err();

    assert!(
        matches!(
            root_error,
            InstallError::InvalidPathKind {
                reason: "managed install path must be a regular directory, not a symlink or file",
                ref path,
            } if *path == layout.bundles_root
        ),
        "{root_error}"
    );
    assert!(foreign_root.is_dir());
}

#[test]
fn active_removal_refuses_a_foreign_replacement_link() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path());
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    let command = layout.bin_dir.join("acacia");
    fs::remove_file(&command).unwrap();
    std::os::unix::fs::symlink("/foreign/acacia", &command).unwrap();

    let error = uninstall_bundle_slot(&layout, &slot.id).unwrap_err();

    assert!(
        matches!(
            error,
            InstallError::UnownedCommandSymlink {
                ref path,
                ref target,
                ..
            } if *path == command && target == Path::new("/foreign/acacia")
        ),
        "{error}"
    );
    assert_eq!(fs::read_link(command).unwrap(), Path::new("/foreign/acacia"));
    assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
    assert!(slot.payload_dir.exists());
    assert!(slot.receipt_path.exists());
}

#[test]
fn named_lock_excludes_a_concurrent_operation() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let first = super::layout::NamedBundleLock::acquire(&layout).unwrap();

    let error = super::layout::NamedBundleLock::acquire(&layout).unwrap_err();

    assert!(
        matches!(
            error,
            InstallError::AcquireLock {
                owner: "development bundle operation",
                ref path,
                ..
            } if *path == layout.lock_path
        ),
        "{error}"
    );
    drop(first);
    assert!(super::layout::NamedBundleLock::acquire(&layout).is_ok());
}

#[test]
fn holds_owner_marker_detects_tree_and_app_markers() {
    let temp = tempfile::tempdir().unwrap();
    let plain = temp.path().join("plain");
    fs::create_dir_all(&plain).unwrap();
    assert!(!super::holds_owner_marker(&plain).unwrap());

    let tree_slot = temp.path().join("custom-tree");
    fs::create_dir_all(&tree_slot).unwrap();
    fs::write(tree_slot.join(super::metadata::BUNDLE_OWNER_FILE), b"").unwrap();
    assert!(super::holds_owner_marker(&tree_slot).unwrap());
    let dev_slot_error = super::validate_outside_dev_slots(&tree_slot.join("bin/acacia")).unwrap_err();
    assert!(
        matches!(
            dev_slot_error,
            InstallError::PathInsideDevSlot { ref path } if *path == tree_slot.join("bin/acacia")
        ),
        "{dev_slot_error}"
    );

    let app_slot = temp.path().join("custom-app.app");
    fs::create_dir_all(app_slot.join("Contents/Resources")).unwrap();
    fs::write(
        app_slot
            .join("Contents/Resources")
            .join(super::metadata::BUNDLE_OWNER_FILE),
        b"",
    )
    .unwrap();
    assert!(super::holds_owner_marker(&app_slot).unwrap());
}

#[test]
fn validate_stable_prefix_rejects_symlink_alias() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    let alias = temp.path().join("alias");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &alias).unwrap();

    let real_canonical = fs::canonicalize(&real).unwrap();
    super::validate_stable_prefix(&real_canonical).unwrap();
    let error = super::validate_stable_prefix(&alias).unwrap_err();
    assert!(
        matches!(
            error,
            InstallError::PrefixChanged {
                ref before,
                ref after,
                ..
            } if *before == alias && *after == real_canonical
        ),
        "{error}"
    );
}
