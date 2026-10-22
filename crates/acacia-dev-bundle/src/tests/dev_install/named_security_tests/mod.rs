#![cfg(unix)]

use std::{fs, path::Path};

use super::{
    activation::activate_bundle, bundle_id::BundleId, inventory::bundle_inventory,
    layout::BundleLayout, metadata::read_active, slot_install::install_bundle_slot,
    slot_uninstall::uninstall_bundle_slot, InstallPlatform,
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

    assert!(lock_error.contains("lock is not a regular file"));
    assert_eq!(fs::read(&foreign_lock).unwrap(), b"keep");

    fs::remove_file(&layout.lock_path).unwrap();
    let foreign_root = temp.path().join("foreign-root");
    fs::create_dir(&foreign_root).unwrap();
    std::os::unix::fs::symlink(&foreign_root, &layout.bundles_root).unwrap();

    let root_error = bundle_inventory(&layout, temp.path()).unwrap_err();

    assert!(root_error.contains("managed install path must be a regular directory"));
    assert!(foreign_root.is_dir());
}

#[test]
fn active_removal_refuses_a_foreign_replacement_link() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path());
    install_bundle_slot(
        &source,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &slot,
        |_| Ok(()),
    )
    .unwrap();
    activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    let command = layout.bin_dir.join("acacia");
    fs::remove_file(&command).unwrap();
    std::os::unix::fs::symlink("/foreign/acacia", &command).unwrap();

    let error = uninstall_bundle_slot(&layout, &slot.id).unwrap_err();

    assert!(error.contains("unowned command symlink"));
    assert_eq!(
        fs::read_link(command).unwrap(),
        Path::new("/foreign/acacia")
    );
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

    assert!(error.contains("another development bundle operation"));
    drop(first);
    assert!(super::layout::NamedBundleLock::acquire(&layout).is_ok());
}
