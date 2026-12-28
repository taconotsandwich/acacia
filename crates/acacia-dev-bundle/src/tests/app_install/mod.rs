use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::Path,
};

use super::*;
use crate::target_platform::BundleTargetPlatform;

fn layout(root: &Path, platform: TargetPlatform) -> Layout {
    Layout::resolve(Some(&root.join("normal prefix")), None, platform).unwrap()
}

fn stage(root: &Path, platform: TargetPlatform, bytes: &[u8]) -> PathBuf {
    let source = root.join("staged");
    let executable = source.join(if platform.is_macos() {
        "Contents/MacOS/acacia-launcher-app"
    } else {
        "bin/acacia-launcher-app"
    });
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable, bytes).unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    source
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let metadata = fs::symlink_metadata(path).unwrap();
        if metadata.file_type().is_symlink() {
            files.insert(
                path.strip_prefix(root).unwrap().to_path_buf(),
                fs::read_link(path).unwrap().as_os_str().as_encoded_bytes().to_vec(),
            );
        } else if metadata.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                visit(root, &entry.unwrap().path(), files);
            }
        } else {
            files.insert(path.strip_prefix(root).unwrap().to_path_buf(), fs::read(path).unwrap());
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

#[test]
fn defaults_and_explicit_prefix_do_not_require_an_installation_id() {
    let root = tempfile::tempdir().unwrap();
    let mac = Layout::resolve(None, None, TargetPlatform::MacOS).unwrap();
    assert_eq!(mac.payload, Path::new("/Applications/acacia.app"));
    let linux = Layout::resolve(None, Some(root.path()), TargetPlatform::Ubuntu).unwrap();
    assert!(linux.payload.ends_with(".local/share/acacia/application"));
    assert!(
        linux
            .desktop
            .unwrap()
            .ends_with(".local/share/applications/acacia.desktop")
    );
    assert!(Layout::resolve(Some(root.path()), None, TargetPlatform::Ubuntu).is_ok());
    let options: InstallOptions = parse_clap("bundle install", &[]).unwrap();
    assert!(options.prefix.is_none());
    assert!(options.signing_identity.is_none());
}

#[test]
fn the_normal_application_is_a_release_build_of_the_full_profile() {
    assert_eq!(release_build_args(), ["full", "--release"]);
}

#[test]
fn install_replace_and_uninstall_preserve_dev_slots_and_command_links() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::Ubuntu);
    let dev = layout.prefix.join("share/acacia/dev-bundles");
    let payload = dev.join("nightly/payload/bin");
    fs::create_dir_all(&payload).unwrap();
    fs::write(payload.join("acacia"), "development executable").unwrap();
    fs::write(dev.join("active.json"), "nightly").unwrap();
    fs::write(dev.join("nightly/receipt.json"), "development receipt").unwrap();
    let bin = layout.prefix.join("bin");
    fs::create_dir(&bin).unwrap();
    symlink(payload.join("acacia"), bin.join("acacia")).unwrap();
    let before_dev = snapshot(&dev);
    let before_bin = snapshot(&bin);
    let preferences = root.path().join("preferences.json");
    fs::write(&preferences, "user preferences").unwrap();
    let source = stage(root.path(), TargetPlatform::Ubuntu, b"first release");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(layout.payload.join("bin/acacia-launcher-app")).unwrap(),
        b"first release"
    );
    assert!(
        fs::read_to_string(layout.desktop.as_ref().unwrap())
            .unwrap()
            .contains("normal prefix/share/acacia/application/bin/acacia-launcher-app\" %f")
    );
    let mime_xml = fs::read_to_string(layout.mime.as_ref().unwrap()).unwrap();
    assert!(mime_xml.contains("application/x-acacia-project"));
    assert!(mime_xml.contains("*.acaprj"));
    let cache = layout.cache.as_ref().unwrap();
    assert_eq!(*cache, layout.prefix.join("share/acacia/engine-cache"));
    assert_eq!(fs::read_dir(cache).unwrap().count(), 0);
    fs::create_dir(cache.join("native-builds")).unwrap();
    fs::write(cache.join("native-builds/runtime"), "compiled").unwrap();
    fs::write(source.join("bin/acacia-launcher-app"), "replacement release").unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(layout.payload.join("bin/acacia-launcher-app")).unwrap(),
        b"replacement release"
    );
    assert_eq!(fs::read(cache.join("native-builds/runtime")).unwrap(), b"compiled");
    assert!(transaction::uninstall(&layout).unwrap());
    assert!(!transaction::uninstall(&layout).unwrap());
    assert!(!layout.payload.exists());
    assert!(!layout.receipt.exists());
    assert!(!cache.exists());
    assert!(!layout.desktop.as_ref().unwrap().exists());
    assert!(!layout.mime.as_ref().unwrap().exists());
    assert_eq!(snapshot(&dev), before_dev);
    assert_eq!(snapshot(&bin), before_bin);
    assert_eq!(fs::read_to_string(preferences).unwrap(), "user preferences");
}

#[test]
fn mac_install_materializes_binaries_and_keeps_ownership_outside_the_signed_app() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::MacOS);
    let source = stage(root.path(), TargetPlatform::MacOS, b"release executable");
    let link = source.join("Contents/MacOS/acacia-launcher-app");
    let binary = root.path().join("cargo-output");
    fs::rename(&link, &binary).unwrap();
    symlink(&binary, &link).unwrap();
    assert_eq!(layout.cache, None, "a macOS app keeps its caches in the user's Library");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |app| {
        assert_eq!(app.extension().unwrap(), "app");
        assert!(!app.join("Contents/MacOS/acacia-launcher-app").is_symlink());
        Ok(())
    })
    .unwrap();
    fs::remove_file(binary).unwrap();
    assert_eq!(
        fs::read(layout.payload.join("Contents/MacOS/acacia-launcher-app")).unwrap(),
        b"release executable"
    );
    assert_eq!(fs::read_dir(&layout.payload).unwrap().count(), 1);
    assert!(layout.installed().unwrap().is_some());
    transaction::uninstall(&layout).unwrap();
}

#[test]
fn signing_failure_preserves_the_previous_installation() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::MacOS);
    let source = stage(root.path(), TargetPlatform::MacOS, b"first release");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    let before = snapshot(&layout.prefix);
    fs::write(source.join("Contents/MacOS/acacia-launcher-app"), "new release").unwrap();
    let error = transaction::install(&source, &layout, |_| Err(crate::BundleError::DesktopHostRequired)).unwrap_err();
    assert!(matches!(error, crate::BundleError::DesktopHostRequired), "{error}");
    assert_eq!(snapshot(&layout.prefix), before);
}

#[test]
fn unowned_and_replaced_applications_are_never_removed() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::MacOS);
    let source = stage(root.path(), TargetPlatform::MacOS, b"release");
    let _lock = layout.lock().unwrap();
    fs::create_dir(&layout.payload).unwrap();
    fs::write(layout.payload.join("unowned"), "keep").unwrap();
    assert!(transaction::install(&source, &layout, |_| Ok(())).is_err());
    assert!(transaction::uninstall(&layout).is_err());
    fs::remove_dir_all(&layout.payload).unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    fs::rename(&layout.payload, root.path().join("owned-app")).unwrap();
    fs::create_dir(&layout.payload).unwrap();
    fs::write(layout.payload.join("replacement"), "keep").unwrap();
    assert!(matches!(
        transaction::uninstall(&layout),
        Err(InstallError::ApplicationReceiptMismatch)
    ));
    assert_eq!(fs::read_to_string(layout.payload.join("replacement")).unwrap(), "keep");
}

#[test]
fn a_changed_device_number_does_not_disown_the_application() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::MacOS);
    let source = stage(root.path(), TargetPlatform::MacOS, b"first release");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    // A receipt naming the device number the volume had before a reboot.
    let application = fs::metadata(&layout.payload).unwrap();
    fs::write(
        &layout.receipt,
        serde_json::json!({
            "command": null,
            "desktop": null,
            "device": application.dev() + 1,
            "inode": application.ino(),
            "kind": "acacia-application",
        })
        .to_string(),
    )
    .unwrap();

    assert!(layout.installed().unwrap().is_some());
    fs::write(source.join("Contents/MacOS/acacia-launcher-app"), "new release").unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(layout.payload.join("Contents/MacOS/acacia-launcher-app")).unwrap(),
        b"new release"
    );
    assert!(layout.installed().unwrap().is_some());
    assert!(transaction::uninstall(&layout).unwrap());
}

#[test]
fn a_replaced_application_stays_refused_on_the_same_device() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::MacOS);
    let source = stage(root.path(), TargetPlatform::MacOS, b"release");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    let owned = fs::metadata(&layout.payload).unwrap();
    fs::rename(&layout.payload, root.path().join("owned-app")).unwrap();
    fs::create_dir(&layout.payload).unwrap();
    fs::write(layout.payload.join("replacement"), "keep").unwrap();
    fs::write(
        &layout.receipt,
        serde_json::json!({
            "command": null,
            "desktop": null,
            "device": fs::metadata(&layout.payload).unwrap().dev(),
            "inode": owned.ino(),
            "kind": "acacia-application",
        })
        .to_string(),
    )
    .unwrap();

    assert!(matches!(
        transaction::install(&source, &layout, |_| Ok(())),
        Err(crate::BundleError::Install(err)) if matches!(err.as_ref(), InstallError::ApplicationReceiptMismatch)
    ));
    assert!(matches!(
        transaction::uninstall(&layout),
        Err(InstallError::ApplicationReceiptMismatch)
    ));
    assert_eq!(fs::read_to_string(layout.payload.join("replacement")).unwrap(), "keep");
}

#[test]
fn dev_destinations_symlinks_and_concurrent_operations_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let inside_dev = Layout::resolve(
        Some(&root.path().join("dev-bundles/nightly")),
        None,
        TargetPlatform::MacOS,
    )
    .unwrap();
    assert!(matches!(inside_dev.lock(), Err(InstallError::PathInsideDevSlot { .. })));
    let layout = layout(root.path(), TargetPlatform::Ubuntu);
    let _lock = layout.lock().unwrap();
    assert!(matches!(
        layout.lock(),
        Err(InstallError::AcquireLock {
            owner: "application operation",
            ..
        })
    ));
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, &layout.payload).unwrap();
    assert!(layout.installed().is_err());
    fs::remove_file(&layout.payload).unwrap();
    symlink(&outside, layout.prefix.join("share/applications")).unwrap();
    assert!(layout.validate().is_err());
}

#[test]
fn modified_desktop_entries_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::Ubuntu);
    let source = stage(root.path(), TargetPlatform::Ubuntu, b"release");
    let _lock = layout.lock().unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    fs::write(layout.desktop.as_ref().unwrap(), "user customized launcher").unwrap();
    assert!(matches!(
        transaction::uninstall(&layout),
        Err(InstallError::ModifiedDesktopEntry { path }) if layout.desktop.as_deref() == Some(path.as_path())
    ));
    assert!(layout.payload.is_dir());
}

#[test]
fn desktop_entries_escape_reserved_characters_in_the_install_path() {
    let root = tempfile::tempdir().unwrap();
    let prefix = root.path().join("quote\"cash$back\\tick`percent%");
    let layout = Layout::resolve(Some(&prefix), None, TargetPlatform::Ubuntu).unwrap();
    let entry = layout.desktop_contents().unwrap();
    assert!(entry.contains(r#"quote\\"cash\\$back\\\\tick\\`percent%%"#), "{entry}");
    assert!(entry.contains("/bin/acacia-launcher-app\" %f\n"), "{entry}");
    assert!(entry.contains("MimeType=application/x-acacia-project;\n"), "{entry}");
    let mime = layout.mime_contents().unwrap();
    assert!(mime.contains("application/x-acacia-project"));
    assert!(mime.contains("<glob pattern=\"*.acaprj\"/>"));
}

fn home_layout(root: &Path, platform: TargetPlatform) -> Layout {
    Layout::resolve(Some(&root.join("normal prefix")), Some(&root.join("home")), platform).unwrap()
}

fn stage_with_cli(root: &Path, platform: TargetPlatform) -> PathBuf {
    let source = stage(root, platform, b"release");
    let cli = source.join(if platform.is_macos() {
        "Contents/MacOS/acacia"
    } else {
        "bin/acacia"
    });
    fs::write(&cli, b"cli").unwrap();
    source
}

#[test]
fn install_links_the_cli_into_the_home_command_directory_and_uninstall_removes_it() {
    for (platform, cli) in [
        (TargetPlatform::MacOS, "Contents/MacOS/acacia"),
        (TargetPlatform::Ubuntu, "bin/acacia"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let layout = home_layout(root.path(), platform);
        let command = root.path().join("home/.local/bin/acacia");
        let source = stage_with_cli(root.path(), platform);
        let _lock = layout.lock().unwrap();

        transaction::install(&source, &layout, |_| Ok(())).unwrap();
        assert_eq!(fs::read_link(&command).unwrap(), layout.payload.join(cli));
        assert_eq!(fs::read(&command).unwrap(), b"cli");
        transaction::install(&source, &layout, |_| Ok(())).unwrap();
        assert_eq!(fs::read_link(&command).unwrap(), layout.payload.join(cli));

        assert!(transaction::uninstall(&layout).unwrap());
        assert!(!command.is_symlink());
        assert!(root.path().join("home/.local/bin").is_dir());
    }
}

#[test]
fn install_and_uninstall_leave_command_paths_they_do_not_own() {
    let root = tempfile::tempdir().unwrap();
    let layout = home_layout(root.path(), TargetPlatform::Ubuntu);
    let bin = root.path().join("home/.local/bin");
    fs::create_dir_all(&bin).unwrap();
    let command = bin.join("acacia");
    let source = stage_with_cli(root.path(), TargetPlatform::Ubuntu);
    let _lock = layout.lock().unwrap();

    fs::write(&command, "user script").unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(fs::read_to_string(&command).unwrap(), "user script");
    assert!(transaction::uninstall(&layout).unwrap());
    assert_eq!(fs::read_to_string(&command).unwrap(), "user script");

    fs::remove_file(&command).unwrap();
    let slot = root.path().join("dev slot/acacia");
    symlink(&slot, &command).unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(fs::read_link(&command).unwrap(), slot);
    assert!(transaction::uninstall(&layout).unwrap());
    assert_eq!(fs::read_link(&command).unwrap(), slot);

    fs::remove_file(&command).unwrap();
    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    assert_eq!(fs::read_link(&command).unwrap(), layout.payload.join("bin/acacia"));
    fs::remove_file(&command).unwrap();
    symlink(&slot, &command).unwrap();
    assert!(transaction::uninstall(&layout).unwrap());
    assert_eq!(fs::read_link(&command).unwrap(), slot);
}

#[test]
fn metadata_symlinks_fail_regular_file_check() {
    let root = tempfile::tempdir().unwrap();
    let layout = layout(root.path(), TargetPlatform::Ubuntu);
    fs::create_dir_all(layout.receipt.parent().unwrap()).unwrap();
    let target = root.path().join("foreign-receipt");
    fs::write(&target, b"{}").unwrap();
    symlink(&target, &layout.receipt).unwrap();

    let error = match layout.installed() {
        Ok(_) => panic!("expected symlinked receipt to fail"),
        Err(error) => error,
    };
    assert!(
        matches!(
            error,
            InstallError::InvalidPathKind {
                reason: "application metadata is not a regular file",
                ref path,
            } if *path == layout.receipt
        ),
        "{error}"
    );
}

#[test]
fn app_install_registers_and_unregisters_local_nuget_source_in_home() {
    let root = tempfile::tempdir().unwrap();
    let layout = home_layout(root.path(), TargetPlatform::Ubuntu);
    let source = stage_with_cli(root.path(), TargetPlatform::Ubuntu);
    let sdk_nupkg = source.join("lib/dotnet/nuget/Acacia.Sdk.0.1.0.nupkg");
    fs::create_dir_all(sdk_nupkg.parent().unwrap()).unwrap();
    fs::write(&sdk_nupkg, b"nupkg").unwrap();

    let nuget_config = layout.nuget_config.as_ref().unwrap();
    let expected_source = layout.bundle_at(&layout.payload).dotnet_sdk_source_dir();
    let _lock = layout.lock().unwrap();

    transaction::install(&source, &layout, |_| Ok(())).unwrap();
    let installed_config = fs::read_to_string(nuget_config).unwrap();
    assert!(
        installed_config.contains(&format!(
            r#"<add key="Acacia" value="{}" />"#,
            expected_source.display()
        )),
        "{installed_config}"
    );

    assert!(transaction::uninstall(&layout).unwrap());
    assert!(!nuget_config.exists());
}

#[test]
fn uninstall_leaves_no_lock_and_no_folder_of_its_own() {
    for platform in [TargetPlatform::Ubuntu, TargetPlatform::MacOS] {
        let root = tempfile::tempdir().unwrap();
        let layout = layout(root.path(), platform);
        let source = stage(root.path(), platform, b"release");

        let lock = layout.lock().unwrap();
        transaction::install(&source, &layout, |_| Ok(())).unwrap();
        assert!(transaction::uninstall(&layout).unwrap());
        layout.remove_lock(lock).unwrap();
        assert_eq!(snapshot(&layout.prefix), BTreeMap::new());
        assert!(!layout.prefix.join("share/acacia").exists());
        assert!(layout.prefix.is_dir());

        let lock = layout.lock().unwrap();
        let slot = layout.payload.with_file_name("dev-bundles");
        fs::create_dir(&slot).unwrap();
        layout.remove_lock(lock).unwrap();
        assert!(slot.is_dir());
        layout.lock().unwrap();
    }
}

#[test]
fn a_removed_lock_file_is_told_from_the_one_in_place() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("lock");
    let file = fs::File::create(&path).unwrap();
    assert!(layout::has_name(&file).unwrap());
    fs::remove_file(&path).unwrap();
    assert!(!layout::has_name(&file).unwrap());
}
