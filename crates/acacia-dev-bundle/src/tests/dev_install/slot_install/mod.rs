use std::fs;

use super::*;
use crate::dev_install::bundle_id::BundleId;

fn stage(root: &Path, contents: &[u8]) -> PathBuf {
    let path = root.join("stage");
    fs::create_dir_all(path.join("bin")).unwrap();
    fs::write(path.join("bin/acacia"), contents).unwrap();
    path
}

#[test]
fn installation_preserves_the_producers_engine_identity_without_git() {
    use acacia_engine_identity::{capture, EngineBuildIdentity, ENGINE_IDENTITY_FILE};

    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("stamped").unwrap());
    let source = stage(temp.path(), b"cli");
    let resources = source.join("resources");
    fs::create_dir(&resources).unwrap();
    let identity = EngineBuildIdentity::new("0.9.0".into(), "d".repeat(40), true).unwrap();
    capture::write(&resources.join(ENGINE_IDENTITY_FILE), &identity).unwrap();
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
    fs::remove_dir_all(&source).unwrap();
    assert_eq!(
        capture::read(
            &slot
                .payload_dir
                .join("resources")
                .join(ENGINE_IDENTITY_FILE)
        )
        .unwrap(),
        identity
    );
}

#[test]
fn installs_and_upgrades_multiple_inactive_slots() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let first = layout.slot(&BundleId::parse("first").unwrap());
    let second = layout.slot(&BundleId::parse("second").unwrap());
    let source = stage(&temp.path().join("initial"), b"one");

    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &first).unwrap();
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &second).unwrap();
    let update = stage(&temp.path().join("update"), b"two");
    install_bundle_slot(
        &update,
        "acacia-ui",
        InstallPlatform::Ubuntu,
        &layout,
        &first,
    )
    .unwrap();

    assert_eq!(
        fs::read(first.payload_dir.join("bin/acacia")).unwrap(),
        b"two"
    );
    assert_eq!(
        fs::read(second.payload_dir.join("bin/acacia")).unwrap(),
        b"one"
    );
    assert_eq!(
        read_optional_receipt(&first).unwrap().unwrap().selector,
        "acacia-ui"
    );
    assert_eq!(read_active(&layout).unwrap(), None);
    assert!(!layout.bin_dir.join("acacia").exists());
}

#[test]
fn refuses_unowned_slot_and_preserves_it() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    fs::create_dir_all(&slot.slot_dir).unwrap();
    fs::write(slot.slot_dir.join("keep"), b"unowned").unwrap();
    let source = stage(temp.path(), b"cli");

    let error =
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap_err();

    assert!(error.contains("unowned bundle slot"));
    assert_eq!(fs::read(slot.slot_dir.join("keep")).unwrap(), b"unowned");
}

#[cfg(unix)]
#[test]
fn upgrading_active_slot_keeps_it_active_and_updates_commands() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let initial = stage(&temp.path().join("initial"), b"old");
    install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu)
        .unwrap();
    let update = stage(&temp.path().join("update"), b"new");
    fs::write(update.join("bin/acacia-launcher-app"), b"launcher").unwrap();

    install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot).unwrap();

    assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
    assert_eq!(
        fs::read(slot.payload_dir.join("bin/acacia")).unwrap(),
        b"new"
    );
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia-launcher-app")).unwrap(),
        slot.payload_dir.join("bin/acacia-launcher-app")
    );
}

#[cfg(unix)]
#[test]
fn failed_staging_preserves_the_active_slot() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let initial = stage(&temp.path().join("initial"), b"old");
    install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu)
        .unwrap();
    let update = stage(&temp.path().join("update"), b"new");
    let external = temp.path().join("external-directory");
    fs::create_dir(&external).unwrap();
    std::os::unix::fs::symlink(&external, update.join("directory-link")).unwrap();

    let error =
        install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot).unwrap_err();

    assert!(error.contains("directory symlink"));
    assert_eq!(
        fs::read(slot.payload_dir.join("bin/acacia")).unwrap(),
        b"old"
    );
    assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        slot.payload_dir.join("bin/acacia")
    );
}

#[cfg(unix)]
#[test]
fn macos_application_slots_link_the_cli_by_its_shared_name() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("app").unwrap());
    let source = temp.path().join("acacia.app");
    fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
    fs::write(source.join("Contents/MacOS/acacia"), b"cli").unwrap();

    install_bundle_slot(&source, "core", InstallPlatform::MacOs, &layout, &slot).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::MacOs)
        .unwrap();

    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        slot.payload_dir.join("Contents/MacOS/acacia")
    );
}
