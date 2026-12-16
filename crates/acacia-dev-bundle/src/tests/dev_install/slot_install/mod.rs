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
    use acacia_engine_identity::{ENGINE_IDENTITY_FILE, EngineBuildIdentity, capture};

    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("stamped").unwrap());
    let source = stage(temp.path(), b"cli");
    let resources = source.join("resources");
    fs::create_dir(&resources).unwrap();
    let identity = EngineBuildIdentity::new("0.9.0".into(), "d".repeat(40), true).unwrap();
    capture::write(&resources.join(ENGINE_IDENTITY_FILE), &identity).unwrap();
    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    fs::remove_dir_all(&source).unwrap();
    assert_eq!(
        capture::read(&slot.payload_dir.join("resources").join(ENGINE_IDENTITY_FILE)).unwrap(),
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

    install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &first, |_, _| Ok(())).unwrap();
    install_bundle_slot(
        &source,
        "core",
        InstallPlatform::Ubuntu,
        &layout,
        &second,
        |_, _| Ok(()),
    )
    .unwrap();
    let update = stage(&temp.path().join("update"), b"two");
    install_bundle_slot(
        &update,
        "acacia-ui",
        InstallPlatform::Ubuntu,
        &layout,
        &first,
        |_, _| Ok(()),
    )
    .unwrap();

    assert_eq!(fs::read(first.payload_dir.join("bin/acacia")).unwrap(), b"two");
    assert_eq!(fs::read(second.payload_dir.join("bin/acacia")).unwrap(), b"one");
    assert_eq!(read_optional_receipt(&first).unwrap().unwrap().selector, "acacia-ui");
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
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap_err();

    assert!(
        matches!(
            error,
            BundleError::Install(ref err)
                if matches!(err.as_ref(), InstallError::UnownedSlot { path } if *path == slot.slot_dir)
        ),
        "{error}"
    );
    assert_eq!(fs::read(slot.slot_dir.join("keep")).unwrap(), b"unowned");
}

#[cfg(unix)]
#[test]
fn upgrading_active_slot_keeps_it_active_and_updates_commands() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let initial = stage(&temp.path().join("initial"), b"old");
    install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    let update = stage(&temp.path().join("update"), b"new");
    fs::write(update.join("bin/acacia-launcher-app"), b"launcher").unwrap();

    install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();

    assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
    assert_eq!(fs::read(slot.payload_dir.join("bin/acacia")).unwrap(), b"new");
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
    install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    let update = stage(&temp.path().join("update"), b"new");
    let external = temp.path().join("external-directory");
    fs::create_dir(&external).unwrap();
    std::os::unix::fs::symlink(&external, update.join("directory-link")).unwrap();

    let error =
        install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap_err();

    assert!(
        matches!(
            error,
            BundleError::Install(ref err)
                if matches!(
                    err.as_ref(),
                    InstallError::InvalidPathKind {
                        reason: "staged bundle contains a directory symlink, which is not installable",
                        path,
                    } if *path == update.join("directory-link")
                )
        ),
        "{error}"
    );
    assert_eq!(fs::read(slot.payload_dir.join("bin/acacia")).unwrap(), b"old");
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

    install_bundle_slot(&source, "core", InstallPlatform::MacOS, &layout, &slot, |_, _| Ok(())).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::MacOS).unwrap();

    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        slot.payload_dir.join("Contents/MacOS/acacia")
    );
}

#[cfg(unix)]
#[test]
fn macos_application_slots_are_sealed_as_owned_real_copies_before_activation() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("app").unwrap());
    let cli = temp.path().join("target/acacia");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fs::write(&cli, b"cli").unwrap();
    let source = temp.path().join("acacia.app");
    fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
    std::os::unix::fs::symlink(&cli, source.join("Contents/MacOS/acacia")).unwrap();
    let marker = |app: &Path| app.join("Contents/Resources/.acacia-dev-bundle-owner");
    let mut sealed = Vec::new();

    install_bundle_slot(&source, "core", InstallPlatform::MacOS, &layout, &slot, |app, _| {
        assert_ne!(app, slot.payload_dir);
        assert!(
            fs::symlink_metadata(app.join("Contents/MacOS/acacia"))
                .unwrap()
                .file_type()
                .is_file()
        );
        assert!(marker(app).is_file());
        assert!(!app.join(".acacia-dev-bundle-owner").exists());
        sealed.push(app.to_path_buf());
        Ok(())
    })
    .unwrap();

    assert_eq!(sealed.len(), 1);
    assert!(marker(&slot.payload_dir).is_file());
    assert!(!slot.payload_dir.join(".acacia-dev-bundle-owner").exists());
    assert!(
        fs::symlink_metadata(source.join("Contents/MacOS/acacia"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn a_failed_seal_leaves_no_slot_behind() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("app").unwrap());
    let source = temp.path().join("acacia.app");
    fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
    fs::write(source.join("Contents/MacOS/acacia"), b"cli").unwrap();

    let error = install_bundle_slot(&source, "core", InstallPlatform::MacOS, &layout, &slot, |_, _| {
        Err(BundleError::DesktopHostRequired)
    })
    .unwrap_err();

    assert!(matches!(error, BundleError::DesktopHostRequired), "{error}");
    assert!(!slot.slot_dir.exists());
    assert_eq!(fs::read_dir(&layout.bundles_root).unwrap().count(), 0);
}

#[test]
fn a_tree_slot_is_finished_as_a_tree_and_never_sealed() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("tree").unwrap());
    let source = stage(temp.path(), b"cli");

    let mut shapes = Vec::new();
    install_bundle_slot(&source, "core", InstallPlatform::MacOS, &layout, &slot, |_, shape| {
        shapes.push(shape);
        Ok(())
    })
    .unwrap();

    assert_eq!(shapes, [BundleShape::Tree]);
    assert!(slot.payload_dir.join(".acacia-dev-bundle-owner").is_file());
}

#[cfg(unix)]
#[test]
fn activate_staged_rolls_back_command_links_when_receipt_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
    let slot = layout.slot(&BundleId::parse("dev").unwrap());
    let initial = stage(&temp.path().join("initial"), b"old");
    install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot, |_, _| Ok(())).unwrap();
    crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu).unwrap();
    let old_receipt = read_optional_receipt(&slot).unwrap().unwrap();
    let staged = stage(&temp.path().join("staged"), b"new");
    fs::write(staged.join("bin/acacia-launcher-app"), b"launcher").unwrap();
    let new_receipt = BundleReceipt {
        id: slot.id.clone(),
        selector: "full".to_string(),
        platform: InstallPlatform::Ubuntu,
        shape: BundleShape::Tree,
        token: "9-9".to_string(),
        commands: vec!["acacia".to_string(), "acacia-launcher-app".to_string()],
    };
    write_owner(&staged, &new_receipt).unwrap();
    let transition = preflight_transition(&layout, Some((&slot, &old_receipt)), (&slot, &new_receipt)).unwrap();
    let backup = sibling_transaction_path(&slot.payload_dir, "backup", &new_receipt.token).unwrap();
    fs::rename(&slot.payload_dir, &backup).unwrap();
    fs::remove_file(&slot.receipt_path).unwrap();
    fs::create_dir(&slot.receipt_path).unwrap();

    let error = activate_staged(
        &staged,
        &new_receipt,
        Some(&old_receipt),
        Some(&backup),
        &slot,
        Some(&transition),
    )
    .unwrap_err();

    assert!(
        matches!(
            error,
            InstallError::IO {
                action: "activate metadata",
                ref path,
                ..
            } if *path == slot.receipt_path
        ),
        "{error}"
    );
    assert!(fs::symlink_metadata(layout.bin_dir.join("acacia-launcher-app")).is_err());
    assert_eq!(
        fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
        slot.payload_dir.join("bin/acacia")
    );
    assert_eq!(fs::read(slot.payload_dir.join("bin/acacia")).unwrap(), b"old");
}
