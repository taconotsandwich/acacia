use std::{fs, path::Path};

use super::*;
use crate::dev_install::{
    InstallPlatform, activation::activate_bundle, metadata::read_active,
    slot_install::install_bundle_slot,
};

fn stage(root: &Path, contents: &[u8]) -> std::path::PathBuf {
    let stage = root.join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    fs::write(stage.join("bin/acacia"), contents).unwrap();
    stage
}

#[cfg(unix)]
#[test]
fn removes_inactive_then_active_slot_without_selecting_another() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let first = layout.slot(&BundleId::parse("first").unwrap());
    let second = layout.slot(&BundleId::parse("second").unwrap());
    let source = stage(temp.path(), b"cli");
    install_bundle_slot(
        &source,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &first,
        |_| Ok(()),
    )
    .unwrap();
    install_bundle_slot(
        &source,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &second,
        |_| Ok(()),
    )
    .unwrap();
    activate_bundle(&layout, &first.id, InstallPlatform::Ubuntu).unwrap();

    assert!(!uninstall_bundle_slot(&layout, &second.id).unwrap());
    assert_eq!(read_active(&layout).unwrap(), Some(first.id.clone()));
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        first.payload_dir.join("bin/acacia")
    );
    assert!(uninstall_bundle_slot(&layout, &first.id).unwrap());

    assert_eq!(read_active(&layout).unwrap(), None);
    assert!(!layout.bin_dir.join("acacia").exists());
    assert!(!first.slot_dir.exists());
    assert!(!second.slot_dir.exists());
}

#[cfg(unix)]
#[test]
fn mismatched_owner_blocks_removal() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path(), b"cli");
    install_bundle_slot(
        &source,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &slot,
        |_| Ok(()),
    )
    .unwrap();
    fs::write(
        slot.payload_dir
            .join(super::super::metadata::BUNDLE_OWNER_FILE),
        b"other\n",
    )
    .unwrap();

    let error = uninstall_bundle_slot(&layout, &slot.id).unwrap_err();

    assert!(error.contains("ownership receipt does not match"));
    assert!(slot.payload_dir.exists());
    assert!(slot.receipt_path.exists());
}
