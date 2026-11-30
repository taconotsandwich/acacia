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
        Err(format!("Kani is not set up: {} is missing", bundle.display()))
    );
    fs::create_dir(&bundle).unwrap();
    fs::create_dir(bundle.join("toolchain")).unwrap();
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
fn a_bundle_without_its_toolchain_is_not_set_up() {
    let home = tempfile::tempdir().unwrap();
    let bundle = home.path().join("kani-0.68.0");
    fs::create_dir(&bundle).unwrap();
    let toolchain = bundle.join("toolchain");
    let not_set_up = Err(format!(
        "Kani is not set up: {} does not lead to Kani's Rust toolchain",
        toolchain.display()
    ));
    assert_eq!(check_bundle(&bundle), not_set_up);
    // Removing the nightly from rustup leaves the bundle's link dangling.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.path().join("nightly-removed"), &toolchain).unwrap();
        assert_eq!(check_bundle(&bundle), not_set_up);
        fs::create_dir(home.path().join("nightly-removed")).unwrap();
        assert_eq!(check_bundle(&bundle), Ok(()));
    }
}

#[test]
fn rustup_may_not_install_kanis_nightly() {
    let command = cargo(Path::new("/workspace"), &["kani", "--version"]);
    assert!(
        command
            .get_envs()
            .any(|env| env == (OsStr::new("RUSTUP_AUTO_INSTALL"), Some(OsStr::new("0"))))
    );
}
