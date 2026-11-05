use std::ffi::OsStr;

use super::*;

#[test]
fn the_bundle_lives_under_kani_home_or_the_home_directory() {
    let root = Path::new("/workspace");
    let home = Some(PathBuf::from("/Users/dev"));
    assert_eq!(
        bundle_dir(root, Some("/opt/kani".to_owned()), home.clone(), "0.68.0"),
        Ok(PathBuf::from("/opt/kani/kani-0.68.0"))
    );
    assert_eq!(
        bundle_dir(root, Some("tools/kani".to_owned()), home.clone(), "0.68.0"),
        Ok(PathBuf::from("/workspace/tools/kani/kani-0.68.0"))
    );
    assert_eq!(
        bundle_dir(root, None, home, "0.68.0"),
        Ok(PathBuf::from("/Users/dev/.kani/kani-0.68.0"))
    );
    assert!(bundle_dir(root, None, None, "0.68.0").is_err());
}

#[test]
fn cargo_install_list_must_record_the_pinned_wrapper() {
    let registry = concat!(
        "cargo-hack v0.6.45:\n",
        "    cargo-hack\n",
        "kani-verifier v0.68.0:\n",
        "    cargo-kani\n",
        "    kani\n",
        "naga-cli v29.0.3:\n",
        "    naga\n",
    );
    assert_eq!(check_wrapper(registry, "0.68.0"), Ok(()));
    let git = concat!(
        "kani-verifier v0.68.0 (https://github.com/model-checking/kani#abc123):\n",
        "    cargo-kani\n",
        "    kani\n",
    );
    assert_eq!(check_wrapper(git, "0.68.0"), Ok(()));
    let newer = concat!("kani-verifier v0.69.0:\n", "    cargo-kani\n", "    kani\n");
    assert_eq!(
        check_wrapper(newer, "0.68.0"),
        Err("kani-verifier 0.69.0 is installed, 0.68.0 is pinned".to_owned())
    );
    let not_installed = Err("kani-verifier is not installed".to_owned());
    let similar = concat!("kani-verifier-extras v0.68.0:\n", "    kani-extras\n");
    assert_eq!(check_wrapper(similar, "0.68.0"), not_installed);
    let absent = concat!("cargo-hack v0.6.45:\n", "    cargo-hack\n");
    assert_eq!(check_wrapper(absent, "0.68.0"), not_installed);
}

#[test]
fn a_missing_or_interrupted_bundle_is_not_set_up() {
    let home = tempfile::tempdir().unwrap();
    let bundle = home.path().join("kani-0.68.0");
    assert_eq!(
        check_bundle(&bundle),
        Err(format!(
            "Kani is not set up: {} is missing",
            bundle.display()
        ))
    );
    fs::create_dir(&bundle).unwrap();
    assert_eq!(check_bundle(&bundle), Ok(()));
    let tarball = home.path().join("kani-0.68.0-aarch64-apple-darwin.tar.gz");
    fs::write(&tarball, b"").unwrap();
    assert_eq!(
        check_bundle(&bundle),
        Err(format!(
            "Kani is not set up: {} is left over from an interrupted setup",
            tarball.display()
        ))
    );
}

#[test]
fn rustup_may_not_install_kanis_nightly() {
    let command = cargo(Path::new("/workspace"), &["kani", "--version"]);
    assert!(command
        .get_envs()
        .any(|env| env == (OsStr::new("RUSTUP_AUTO_INSTALL"), Some(OsStr::new("0")))));
}

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

/// A committed repository with one package and files outside it.
fn committed_workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir_all(root.join("crates/alpha/src")).unwrap();
    std::fs::create_dir_all(root.join("external/ui")).unwrap();
    std::fs::write(
        root.join("crates/alpha/src/lib.rs"),
        b"pub fn value() -> u8 { 1 }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("external/ui/theme.slint"),
        b"export component Theme {}\n",
    )
    .unwrap();
    std::fs::write(root.join("external/ui/fixture.bin"), b"\0baseline").unwrap();
    for args in [
        &["init"][..],
        &["config", "user.email", "test@example.com"],
        &["config", "user.name", "Kani Test"],
        &["config", "commit.gpgsign", "false"],
        &["add", "."],
        &["commit", "-m", "workspace"],
    ] {
        git(root, args);
    }
    temp
}

#[test]
fn whole_tree_fingerprint_follows_files_added_outside_a_package() {
    let temp = committed_workspace();
    let root = temp.path();
    let first = whole_tree_source_identity(root).unwrap();

    std::fs::write(
        root.join("external/ui/new_panel.slint"),
        b"export component NewPanel {}\n",
    )
    .unwrap();
    assert_eq!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "a file Git does not track is not a source input"
    );

    git(root, &["add", "external/ui/new_panel.slint"]);
    assert_ne!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "new authored inputs outside the package directory must change the source identity"
    );
}

#[test]
fn whole_tree_fingerprint_distinguishes_dirty_binary_contents() {
    let temp = committed_workspace();
    let root = temp.path();
    let binary = root.join("external/ui/fixture.bin");

    std::fs::write(&binary, b"\0first-dirty-content").unwrap();
    let first = whole_tree_source_identity(root).unwrap();
    std::fs::write(&binary, b"\0second-dirty-content").unwrap();

    assert_ne!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "two non-HEAD binary revisions must not collapse to Git's generic binary diff marker"
    );
}
