use std::{fs, path::Path};

use super::*;
use crate::dev_install::{InstallPlatform, slot_install::install_bundle_slot};

fn stage(root: &Path, commands: &[&str]) -> std::path::PathBuf {
    let stage = root.join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    for command in commands {
        fs::write(stage.join("bin").join(command), command.as_bytes()).unwrap();
    }
    stage
}

#[cfg(unix)]
#[test]
fn activation_switches_commands_atomically_between_slots() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let first = layout.slot(&BundleId::parse("first").unwrap());
    let second = layout.slot(&BundleId::parse("second").unwrap());
    let first_stage = stage(&temp.path().join("first"), &["acacia", "acacia-launcher-app"]);
    let second_stage = stage(&temp.path().join("second"), &["acacia"]);
    install_bundle_slot(
        &first_stage,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &first,
        |_, _| Ok(()),
    )
    .unwrap();
    install_bundle_slot(
        &second_stage,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &second,
        |_, _| Ok(()),
    )
    .unwrap();

    assert!(activate_bundle(&layout, &first.id, InstallPlatform::Ubuntu).unwrap());
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        first.payload_dir.join("bin/acacia")
    );
    assert!(layout.bin_dir.join("acacia-launcher-app").exists());
    assert!(activate_bundle(&layout, &second.id, InstallPlatform::Ubuntu).unwrap());

    assert_eq!(read_active(&layout).unwrap(), Some(second.id.clone()));
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        second.payload_dir.join("bin/acacia")
    );
    assert!(!layout.bin_dir.join("acacia-launcher-app").exists());
    assert!(!activate_bundle(&layout, &second.id, InstallPlatform::Ubuntu).unwrap());
}

#[cfg(unix)]
#[test]
fn activation_refuses_foreign_command_links() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path(), &["acacia"]);
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    fs::create_dir_all(&layout.bin_dir).unwrap();
    std::os::unix::fs::symlink("/foreign/acacia", layout.bin_dir.join("acacia")).unwrap();

    let error = activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap_err();

    assert!(error.contains("unowned command symlink"));
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        Path::new("/foreign/acacia")
    );
    assert_eq!(read_active(&layout).unwrap(), None);
}

#[test]
fn activation_rejects_a_bundle_for_another_host() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path(), &["acacia"]);
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();

    let error = activate_bundle(&layout, &slot.id, InstallPlatform::Fedora).unwrap_err();

    assert!(error.contains("cannot be activated"));
    assert_eq!(read_active(&layout).unwrap(), None);
    assert!(!layout.bin_dir.join("acacia").exists());
}

#[cfg(unix)]
#[test]
fn reactivating_an_already_active_slot_validates_command_links() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let source = stage(temp.path(), &["acacia"]);
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    assert!(!activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap());

    fs::remove_file(layout.bin_dir.join("acacia")).unwrap();
    let error = activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap_err();
    assert!(error.contains("active command link is inconsistent"), "{error}");
}
