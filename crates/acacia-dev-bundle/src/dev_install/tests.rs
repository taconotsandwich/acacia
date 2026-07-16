use std::fs::{self, OpenOptions};

use super::*;
use crate::dev_install::copy::copy_path_following_file_links;
use crate::dev_install::receipt::{write_receipt_atomic, INSTALL_MARKER_FILE};

fn tree_stage(root: &Path, contents: &[u8]) -> PathBuf {
    let stage = root.join("stage");
    fs::create_dir_all(stage.join("bin")).unwrap();
    fs::write(stage.join("bin/acacia"), contents).unwrap();
    stage
}

#[test]
fn install_options_forward_only_build_arguments() {
    let options = InstallOptions::parse(vec![
        "ui".to_string(),
        "--".to_string(),
        "--prefix".to_string(),
        "/opt/acacia-dev".to_string(),
        "--release".to_string(),
        "--target-platform=ubuntu".to_string(),
    ])
    .unwrap();

    assert_eq!(options.selector, "ui");
    assert_eq!(options.prefix, Some(PathBuf::from("/opt/acacia-dev")));
    assert_eq!(options.target_platform, Some(InstallPlatform::Ubuntu));
    assert_eq!(
        options.build_args,
        vec!["ui", "--release", "--target-platform=ubuntu"]
    );
}

#[test]
fn install_requires_a_selector_and_rejects_foreign_targets() {
    assert!(InstallOptions::parse(Vec::new())
        .unwrap_err()
        .contains("requires a build selector"));
    let options = InstallOptions::parse(vec![
        "core".to_string(),
        "--target-platform=fedora".to_string(),
    ])
    .unwrap();
    assert!(options
        .validate_host_target(InstallPlatform::Ubuntu)
        .unwrap_err()
        .contains("does not match host"));
}

#[test]
fn help_is_an_install_selector_and_not_an_uninstall_alias() {
    let install = InstallOptions::parse(vec!["help".to_string()]).unwrap();
    assert_eq!(install.selector, "help");
    assert_eq!(install.build_args, vec!["help"]);
    assert!(!install.help);

    let uninstall_error = UninstallOptions::parse(vec!["help".to_string()]).unwrap_err();
    assert!(uninstall_error.contains("unknown uninstall option 'help'"));
}

#[test]
fn prefixes_must_be_absolute_and_are_resolved_before_use() {
    let install_error = InstallOptions::parse(vec![
        "ui".to_string(),
        "--prefix".to_string(),
        "relative/install".to_string(),
    ])
    .unwrap_err();
    assert!(install_error.contains("--prefix must be an absolute path"));

    let uninstall_error =
        UninstallOptions::parse(vec!["--prefix=relative/install".to_string()]).unwrap_err();
    assert!(uninstall_error.contains("--prefix must be an absolute path"));

    assert_eq!(
        parse_prefix("/tmp/acacia/../acacia-dev").unwrap(),
        PathBuf::from("/tmp/acacia/../acacia-dev")
    );
    assert_eq!(
        canonicalize_available_path(Path::new("/tmp/acacia/../acacia-dev"), "--prefix").unwrap(),
        fs::canonicalize("/tmp").unwrap().join("acacia-dev")
    );
    assert!(InstallLocations::resolve(
        InstallPlatform::MacOs,
        None,
        Some(Path::new("relative-home"))
    )
    .unwrap_err()
    .contains("HOME must be an absolute path"));
    assert!(InstallLocations::resolve(
        InstallPlatform::MacOs,
        Some(Path::new("/tmp/acacia-prefix")),
        Some(Path::new("relative-home"))
    )
    .is_ok());
}

#[cfg(unix)]
#[test]
fn parent_components_are_resolved_after_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().join("base");
    let other = temp.path().join("other");
    let inner = other.join("inner");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&inner).unwrap();
    std::os::unix::fs::symlink(&inner, base.join("link")).unwrap();
    let requested = base.join("link/../install");

    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&requested), None).unwrap();

    assert_eq!(
        locations.bin_dir,
        fs::canonicalize(&other).unwrap().join("install/bin")
    );
}

#[cfg(unix)]
#[test]
fn symlinked_prefixes_resolve_to_one_install_location() {
    let temp = tempfile::tempdir().unwrap();
    let real_prefix = temp.path().join("real-prefix");
    let alias_prefix = temp.path().join("alias-prefix");
    fs::create_dir_all(&real_prefix).unwrap();
    std::os::unix::fs::symlink(&real_prefix, &alias_prefix).unwrap();
    let canonical_prefix = fs::canonicalize(&real_prefix).unwrap();
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&alias_prefix), None).unwrap();

    assert_eq!(locations.bin_dir, canonical_prefix.join("bin"));
    assert_eq!(
        locations.tree_dir,
        canonical_prefix.join("share/acacia/acacia-ubuntu")
    );

    let source = tree_stage(temp.path(), b"cli");
    install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap();
    cmd_uninstall(vec![format!("--prefix={}", real_prefix.display())]).unwrap();

    assert!(!locations.tree_dir.exists());
    assert!(!locations.receipt_path.exists());
    assert!(fs::symlink_metadata(locations.bin_dir.join("acacia")).is_err());
}

#[test]
fn default_and_custom_locations_preserve_platform_layouts() {
    let home = Path::new("/Users/acacia");
    let mac = InstallLocations::resolve(InstallPlatform::MacOs, None, Some(home)).unwrap();
    assert_eq!(mac.bin_dir, home.join(".local/bin"));
    assert_eq!(mac.tree_dir, home.join(".local/share/acacia/acacia-macos"));
    assert_eq!(
        mac.app_dir,
        Some(home.join(".local/Applications/Acacia.app"))
    );
    assert_eq!(
        mac.receipt_path,
        home.join(".local/share/acacia/dev-install.json")
    );

    let prefix = Path::new("/srv/acacia");
    let linux = InstallLocations::resolve(InstallPlatform::SteamOs, Some(prefix), None).unwrap();
    assert_eq!(linux.bin_dir, prefix.join("bin"));
    assert_eq!(linux.tree_dir, prefix.join("share/acacia/acacia-steamos"));
    assert_eq!(linux.app_dir, None);
}

#[cfg(unix)]
#[test]
fn default_and_explicit_default_prefix_share_one_macos_layout() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let default_locations =
        InstallLocations::resolve(InstallPlatform::MacOs, None, Some(&home)).unwrap();
    let explicit_prefix = home.join(".local");
    let explicit_locations = InstallLocations::resolve(
        InstallPlatform::MacOs,
        Some(&explicit_prefix),
        Some(Path::new("relative-home-is-ignored")),
    )
    .unwrap();

    assert_eq!(default_locations.app_dir, explicit_locations.app_dir);
    assert_eq!(
        default_locations.receipt_path,
        explicit_locations.receipt_path
    );

    let app_stage = temp.path().join("Acacia.app");
    fs::create_dir_all(app_stage.join("Contents/MacOS")).unwrap();
    fs::write(app_stage.join("Contents/MacOS/acacia-cli"), b"cli").unwrap();
    install_staged_bundle(&app_stage, InstallPlatform::MacOs, &default_locations).unwrap();
    let receipt = read_install_receipt(&explicit_locations.receipt_path).unwrap();

    uninstall_recorded(&receipt, &explicit_locations).unwrap();

    assert!(!default_locations.app_dir.unwrap().exists());
    assert!(!explicit_locations.receipt_path.exists());
}

#[cfg(unix)]
#[test]
fn tree_install_dereferences_files_and_records_owned_commands() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("stage");
    let built_cli = temp.path().join("built-acacia");
    fs::create_dir_all(source.join("bin")).unwrap();
    fs::write(&built_cli, b"cli").unwrap();
    std::os::unix::fs::symlink(&built_cli, source.join("bin/acacia")).unwrap();
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();

    let installed = install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap();

    assert_eq!(installed, locations.tree_dir);
    assert_eq!(
        fs::read(locations.tree_dir.join("bin/acacia")).unwrap(),
        b"cli"
    );
    assert!(locations.tree_dir.join(INSTALL_MARKER_FILE).is_file());
    assert!(locations.receipt_path.is_file());
    assert_eq!(
        fs::read_link(locations.bin_dir.join("acacia")).unwrap(),
        locations.tree_dir.join("bin/acacia")
    );
    assert!(fs::symlink_metadata(locations.bin_dir.join("acacia-launcher")).is_err());
}

#[cfg(unix)]
#[test]
fn install_refuses_symlinked_managed_directories() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");

    for name in ["share", "bin"] {
        let prefix = temp.path().join(format!("{name}-prefix"));
        let external = temp.path().join(format!("{name}-external"));
        fs::create_dir_all(&prefix).unwrap();
        fs::create_dir_all(&external).unwrap();
        std::os::unix::fs::symlink(&external, prefix.join(name)).unwrap();
        let locations =
            InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();

        let error =
            install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap_err();

        assert!(error.contains("managed install path must be a regular directory"));
        assert_eq!(fs::read_dir(&external).unwrap().count(), 0);
        assert!(!locations.tree_dir.exists());
        assert!(!locations.receipt_path.exists());
    }
}

#[test]
fn install_lock_rejects_a_concurrent_operation() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();
    fs::create_dir_all(&locations.tree_root).unwrap();
    let lock_path = locations.tree_root.join(INSTALL_LOCK_FILE);
    let held_lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .unwrap();
    held_lock.try_lock().unwrap();

    let error = install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap_err();

    assert!(error.contains("another Acacia development install operation"));
    assert!(!locations.tree_dir.exists());
    assert!(!locations.receipt_path.exists());
}

#[cfg(unix)]
#[test]
fn staged_copy_rejects_directory_symlinks_and_nested_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let outside = temp.path().join("outside");
    let destination = temp.path().join("destination");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, source.join("linked-directory")).unwrap();

    let symlink_error = copy_path_following_file_links(&source, &destination).unwrap_err();

    assert!(symlink_error.contains("directory symlink"));
    assert!(!destination.exists());

    fs::remove_file(source.join("linked-directory")).unwrap();
    fs::create_dir_all(source.join("nested")).unwrap();
    let nested_destination = source.join("nested/copy");
    let nested_error = copy_path_following_file_links(&source, &nested_destination).unwrap_err();

    assert!(nested_error.contains("nested inside staged bundle"));
    assert!(!nested_destination.exists());
}

#[test]
fn receipt_rejects_tokens_that_can_escape_transaction_paths() {
    let temp = tempfile::tempdir().unwrap();
    let receipt_path = temp.path().join("dev-install.json");
    fs::write(
        &receipt_path,
        r#"{
            "schema": 1,
            "platform": "ubuntu",
            "shape": "tree",
            "token": "../../escape",
            "commands": ["acacia"]
        }"#,
    )
    .unwrap();

    let error = read_install_receipt(&receipt_path).unwrap_err();

    assert!(error.contains("invalid token"));
}

#[cfg(unix)]
#[test]
fn receipt_write_refuses_a_preexisting_temporary_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();
    install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap();
    let receipt = read_install_receipt(&locations.receipt_path).unwrap();
    fs::remove_file(&locations.receipt_path).unwrap();

    let victim = temp.path().join("victim");
    fs::write(&victim, b"untouched").unwrap();
    let temporary = locations
        .receipt_path
        .parent()
        .unwrap()
        .join(format!(".dev-install-{}.tmp", receipt.token));
    std::os::unix::fs::symlink(&victim, &temporary).unwrap();

    let error = write_receipt_atomic(&locations.receipt_path, &receipt).unwrap_err();

    assert!(error.contains("create receipt"));
    assert_eq!(fs::read(&victim).unwrap(), b"untouched");
    assert_eq!(fs::read_link(&temporary).unwrap(), victim);
}

#[cfg(unix)]
#[test]
fn install_refuses_symlinked_receipt_and_lock_files() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let receipt_prefix = temp.path().join("receipt-prefix");
    let receipt_locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&receipt_prefix), None).unwrap();
    install_staged_bundle(&source, InstallPlatform::Ubuntu, &receipt_locations).unwrap();
    let receipt_contents = fs::read(&receipt_locations.receipt_path).unwrap();
    fs::remove_file(&receipt_locations.receipt_path).unwrap();
    let receipt_victim = temp.path().join("receipt-victim");
    fs::write(&receipt_victim, &receipt_contents).unwrap();
    std::os::unix::fs::symlink(&receipt_victim, &receipt_locations.receipt_path).unwrap();

    let receipt_error =
        install_staged_bundle(&source, InstallPlatform::Ubuntu, &receipt_locations).unwrap_err();

    assert!(receipt_error.contains("receipt must be a regular file"));
    assert_eq!(fs::read(&receipt_victim).unwrap(), receipt_contents);

    let lock_prefix = temp.path().join("lock-prefix");
    let lock_locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&lock_prefix), None).unwrap();
    fs::create_dir_all(&lock_locations.tree_root).unwrap();
    let lock_victim = temp.path().join("lock-victim");
    fs::write(&lock_victim, b"untouched").unwrap();
    let lock_path = lock_locations.tree_root.join(INSTALL_LOCK_FILE);
    std::os::unix::fs::symlink(&lock_victim, &lock_path).unwrap();

    let lock_error =
        install_staged_bundle(&source, InstallPlatform::Ubuntu, &lock_locations).unwrap_err();

    assert!(lock_error.contains("install lock is not a regular file"));
    assert_eq!(fs::read(&lock_victim).unwrap(), b"untouched");
    assert_eq!(fs::read_link(lock_path).unwrap(), lock_victim);
}

#[cfg(unix)]
#[test]
fn install_preflights_unowned_command_paths_before_copying() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();
    fs::create_dir_all(&locations.bin_dir).unwrap();
    let unowned_target = temp.path().join("another-tool");
    std::os::unix::fs::symlink(&unowned_target, locations.bin_dir.join("acacia")).unwrap();

    let error = install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap_err();

    assert!(error.contains("refusing to replace unowned command symlink"));
    assert_eq!(
        fs::read_link(locations.bin_dir.join("acacia")).unwrap(),
        unowned_target
    );
    assert!(!locations.tree_dir.exists());

    fs::remove_file(locations.bin_dir.join("acacia")).unwrap();
    std::os::unix::fs::symlink(
        locations.tree_dir.join("bin/acacia"),
        locations.bin_dir.join("acacia"),
    )
    .unwrap();
    let error = install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap_err();
    assert!(error.contains("refusing to replace unowned command symlink"));

    fs::remove_file(locations.bin_dir.join("acacia")).unwrap();
    fs::write(locations.bin_dir.join("acacia"), b"unowned-command").unwrap();
    let error = install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap_err();
    assert!(error.contains("refusing to replace non-symlink command path"));
    assert_eq!(
        fs::read(locations.bin_dir.join("acacia")).unwrap(),
        b"unowned-command"
    );
    assert!(!locations.tree_dir.exists());
}

#[cfg(unix)]
#[test]
fn install_refuses_unrecorded_tree_and_app_payloads() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"new-cli");
    let linux_prefix = temp.path().join("linux-prefix");
    let linux =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&linux_prefix), None).unwrap();
    fs::create_dir_all(linux.tree_dir.join("bin")).unwrap();
    fs::write(linux.tree_dir.join("bin/acacia"), b"existing-cli").unwrap();

    let tree_error = install_staged_bundle(&source, InstallPlatform::Ubuntu, &linux).unwrap_err();
    assert!(tree_error.contains("unowned install payload"));
    assert_eq!(
        fs::read(linux.tree_dir.join("bin/acacia")).unwrap(),
        b"existing-cli"
    );

    let app_source = temp.path().join("app-stage");
    fs::create_dir_all(app_source.join("Contents/MacOS")).unwrap();
    fs::write(app_source.join("Contents/MacOS/acacia-cli"), b"new-cli").unwrap();
    let mac_prefix = temp.path().join("mac-prefix");
    let mac = InstallLocations::resolve(InstallPlatform::MacOs, Some(&mac_prefix), None).unwrap();
    let app_dir = mac.app_dir.as_ref().unwrap();
    fs::create_dir_all(app_dir.join("Contents/MacOS")).unwrap();
    fs::write(app_dir.join("Contents/MacOS/acacia-cli"), b"existing-cli").unwrap();

    let app_error = install_staged_bundle(&app_source, InstallPlatform::MacOs, &mac).unwrap_err();
    assert!(app_error.contains("unowned install payload"));
    assert_eq!(
        fs::read(app_dir.join("Contents/MacOS/acacia-cli")).unwrap(),
        b"existing-cli"
    );
}

#[cfg(unix)]
#[test]
fn failed_staging_keeps_the_previous_recorded_install() {
    let temp = tempfile::tempdir().unwrap();
    let initial = tree_stage(&temp.path().join("initial"), b"old-cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Fedora, Some(&prefix), None).unwrap();
    install_staged_bundle(&initial, InstallPlatform::Fedora, &locations).unwrap();

    let update = temp.path().join("update");
    fs::create_dir_all(update.join("bin")).unwrap();
    fs::write(update.join("bin/acacia"), b"new-cli").unwrap();
    std::os::unix::fs::symlink("missing", update.join("broken-link")).unwrap();

    assert!(install_staged_bundle(&update, InstallPlatform::Fedora, &locations).is_err());
    assert_eq!(
        fs::read(locations.tree_dir.join("bin/acacia")).unwrap(),
        b"old-cli"
    );
    assert!(locations.receipt_path.is_file());
    assert_eq!(
        fs::read_link(locations.bin_dir.join("acacia")).unwrap(),
        locations.tree_dir.join("bin/acacia")
    );
}

#[cfg(unix)]
#[test]
fn uninstall_uses_the_receipt_and_preserves_unowned_paths() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Fedora, Some(&prefix), None).unwrap();
    install_staged_bundle(&source, InstallPlatform::Fedora, &locations).unwrap();
    let sibling = locations.tree_root.join("acacia-ubuntu");
    fs::create_dir_all(&sibling).unwrap();
    fs::write(sibling.join("keep"), b"keep").unwrap();
    std::os::unix::fs::symlink(
        "/somewhere/else/editor",
        locations.bin_dir.join("acacia-editor-shell"),
    )
    .unwrap();
    fs::write(locations.bin_dir.join("unrelated"), b"keep").unwrap();

    let receipt = read_install_receipt(&locations.receipt_path).unwrap();
    assert_eq!(receipt.platform(), InstallPlatform::Fedora);
    cmd_uninstall(vec![format!("--prefix={}", prefix.display())]).unwrap();

    assert!(!locations.tree_dir.exists());
    assert!(!locations.receipt_path.exists());
    assert!(!locations.bin_dir.join("acacia").exists());
    assert_eq!(fs::read(sibling.join("keep")).unwrap(), b"keep");
    assert_eq!(
        fs::read_link(locations.bin_dir.join("acacia-editor-shell")).unwrap(),
        PathBuf::from("/somewhere/else/editor")
    );
    assert_eq!(
        fs::read(locations.bin_dir.join("unrelated")).unwrap(),
        b"keep"
    );
}

#[cfg(unix)]
#[test]
fn mismatched_marker_blocks_uninstall() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();
    install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap();
    fs::write(
        locations.tree_dir.join(INSTALL_MARKER_FILE),
        b"not-the-receipt-token\n",
    )
    .unwrap();
    let receipt = read_install_receipt(&locations.receipt_path).unwrap();

    let error = uninstall_recorded(&receipt, &locations).unwrap_err();

    assert!(error.contains("ownership receipt does not match"));
    assert!(locations.tree_dir.exists());
    assert!(locations.receipt_path.exists());
}

#[cfg(unix)]
#[test]
fn symlinked_marker_blocks_uninstall() {
    let temp = tempfile::tempdir().unwrap();
    let source = tree_stage(temp.path(), b"cli");
    let prefix = temp.path().join("prefix");
    let locations =
        InstallLocations::resolve(InstallPlatform::Ubuntu, Some(&prefix), None).unwrap();
    install_staged_bundle(&source, InstallPlatform::Ubuntu, &locations).unwrap();
    let receipt = read_install_receipt(&locations.receipt_path).unwrap();
    let marker = locations.tree_dir.join(INSTALL_MARKER_FILE);
    fs::remove_file(&marker).unwrap();
    let external_marker = temp.path().join("external-marker");
    fs::write(&external_marker, format!("{}\n", receipt.token)).unwrap();
    std::os::unix::fs::symlink(&external_marker, &marker).unwrap();

    let error = uninstall_recorded(&receipt, &locations).unwrap_err();

    assert!(error.contains("ownership marker is not a regular file"));
    assert!(locations.tree_dir.exists());
    assert!(locations.receipt_path.exists());
    assert_eq!(fs::read_link(marker).unwrap(), external_marker);
}

#[cfg(unix)]
#[test]
fn macos_install_transitions_between_app_and_tree_shapes() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("prefix");
    let locations = InstallLocations::resolve(InstallPlatform::MacOs, Some(&prefix), None).unwrap();
    let app_stage = temp.path().join("acacia.app");
    fs::create_dir_all(app_stage.join("Contents/MacOS")).unwrap();
    fs::write(app_stage.join("Contents/MacOS/acacia-cli"), b"app-cli").unwrap();

    install_staged_bundle(&app_stage, InstallPlatform::MacOs, &locations).unwrap();
    let app_dir = locations.app_dir.as_ref().unwrap();
    assert_eq!(
        fs::read(app_dir.join("Contents/MacOS/acacia-cli")).unwrap(),
        b"app-cli"
    );

    let tree_stage = tree_stage(&temp.path().join("headless"), b"tree-cli");
    install_staged_bundle(&tree_stage, InstallPlatform::MacOs, &locations).unwrap();
    assert!(!app_dir.exists());
    assert_eq!(
        fs::read(locations.tree_dir.join("bin/acacia")).unwrap(),
        b"tree-cli"
    );

    install_staged_bundle(&app_stage, InstallPlatform::MacOs, &locations).unwrap();
    assert!(!locations.tree_dir.exists());
    assert_eq!(
        fs::read_link(locations.bin_dir.join("acacia")).unwrap(),
        app_dir.join("Contents/MacOS/acacia-cli")
    );

    let receipt = read_install_receipt(&locations.receipt_path).unwrap();
    uninstall_recorded(&receipt, &locations).unwrap();
    assert!(!app_dir.exists());
    assert!(!locations.bin_dir.join("acacia").exists());
}
