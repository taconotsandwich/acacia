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

    assert!(
        matches!(
            error,
            InstallError::UnownedCommandSymlink {
                ref path,
                ref target,
                ..
            } if *path == layout.bin_dir.join("acacia") && target == Path::new("/foreign/acacia")
        ),
        "{error}"
    );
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

    assert!(
        matches!(
            error,
            InstallError::BundlePlatformMismatch {
                ref id,
                target_platform: "ubuntu",
                host_platform: "fedora",
                uninstall_first: false,
            } if id == "dev"
        ),
        "{error}"
    );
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
    assert!(
        matches!(
            error,
            InstallError::ActiveLinkInconsistent { ref path } if *path == layout.bin_dir.join("acacia")
        ),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn dev_slot_activation_switches_and_uninstall_cleans_local_nuget_source() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), Some(&home)).unwrap();
    let first = layout.slot(&BundleId::parse("slot-a").unwrap());
    let second = layout.slot(&BundleId::parse("slot-b").unwrap());
    let source_a = stage(&temp.path().join("src-a"), &["acacia"]);
    let source_b = stage(&temp.path().join("src-b"), &["acacia"]);
    for src in [&source_a, &source_b] {
        let nuget = src.join("lib/dotnet/nuget");
        fs::create_dir_all(&nuget).unwrap();
        fs::write(nuget.join("Acacia.Sdk.0.1.0.nupkg"), b"nupkg").unwrap();
    }

    install_bundle_slot(&source_a, "core", InstallPlatform::Ubuntu, &layout, &first, |_, _| {
        Ok(())
    })
    .unwrap();
    install_bundle_slot(&source_b, "core", InstallPlatform::Ubuntu, &layout, &second, |_, _| {
        Ok(())
    })
    .unwrap();

    let nuget_config = layout.nuget_config.as_ref().unwrap();
    assert!(!nuget_config.exists(), "inactive slot install must not register source");

    activate_bundle(&layout, &first.id, InstallPlatform::Ubuntu).unwrap();
    let first_source = first.payload_dir.join("lib/dotnet/nuget");
    assert!(
        fs::read_to_string(nuget_config)
            .unwrap()
            .contains(&first_source.display().to_string())
    );

    activate_bundle(&layout, &second.id, InstallPlatform::Ubuntu).unwrap();
    let second_source = second.payload_dir.join("lib/dotnet/nuget");
    let after_switch = fs::read_to_string(nuget_config).unwrap();
    assert!(after_switch.contains(&second_source.display().to_string()));
    assert!(!after_switch.contains(&first_source.display().to_string()));

    super::super::slot_uninstall::uninstall_bundle_slot(&layout, &second.id).unwrap();
    let after_uninstall = fs::read_to_string(nuget_config).unwrap();
    assert!(!after_uninstall.contains(r#"key="Acacia""#), "{after_uninstall}");
}
