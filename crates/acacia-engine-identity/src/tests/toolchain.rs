use super::*;

fn value(command: &Command) -> Option<&OsStr> {
    command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new("RUSTUP_TOOLCHAIN"))
        .and_then(|(_, value)| value)
}

#[test]
fn reads_the_toml_pin() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = '1.99.0'\nprofile = 'minimal'\ncomponents = ['rust-src']\n",
    )
    .unwrap();
    let mut command = Command::new("cargo");
    configure_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), Some(OsStr::new("1.99.0")));
}

#[test]
fn a_pin_without_the_toml_extension_is_not_read() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("rust-toolchain"), "stable\n").unwrap();
    let mut command = Command::new("cargo");
    configure_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), None);

    fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = 'nightly'\n",
    )
    .unwrap();
    configure_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), Some(OsStr::new("nightly")));
}

#[test]
fn caller_and_command_overrides_skip_reading_the_pin() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("rust-toolchain.toml"), "invalid TOML").unwrap();
    let mut inherited = Command::new("cargo");
    configure_with_environment(&mut inherited, temp.path(), true).unwrap();
    assert_eq!(inherited.get_envs().count(), 0);
    for override_value in [Some("nightly"), Some(""), None] {
        let mut command = Command::new("cargo");
        if let Some(value) = override_value {
            command.env("RUSTUP_TOOLCHAIN", value);
        } else {
            command.env_remove("RUSTUP_TOOLCHAIN");
        }
        configure_with_environment(&mut command, temp.path(), false).unwrap();
        assert_eq!(value(&command), override_value.map(OsStr::new));
        assert_eq!(command.get_envs().count(), 1);
    }
}

#[test]
fn missing_pin_leaves_the_command_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new("cargo");
    command.env("EXISTING", "value");
    configure_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), None);
    assert_eq!(command.get_envs().count(), 1);
}

#[test]
fn invalid_pins_report_the_source_path() {
    let parse_temp = tempfile::tempdir().unwrap();
    let parse_path = parse_temp.path().join("rust-toolchain.toml");
    fs::write(&parse_path, "invalid TOML").unwrap();
    let mut command = Command::new("cargo");
    let error = configure_with_environment(&mut command, parse_temp.path(), false).unwrap_err();
    assert!(
        matches!(error, ToolchainError::ParsePin { path, .. } if path == parse_path),
        "expected ParsePin for {}",
        parse_path.display()
    );
    assert_eq!(value(&command), None);

    for contents in ["[toolchain]\ncomponents = []\n", "[toolchain]\nchannel = ''\n"] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("rust-toolchain.toml");
        fs::write(&path, contents).unwrap();
        let mut command = Command::new("cargo");
        let error = configure_with_environment(&mut command, temp.path(), false).unwrap_err();
        assert!(
            matches!(error, ToolchainError::MissingChannel { path: ref error_path } if error_path == &path),
            "expected MissingChannel for {}, got {error}",
            path.display()
        );
        assert_eq!(value(&command), None);
    }
}

/// A `bin` directory under `root` holding an empty stand-in for `cargo`.
fn cargo_bin(root: &Path) -> PathBuf {
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join(format!("cargo{}", std::env::consts::EXE_SUFFIX)), "").unwrap();
    bin
}

#[test]
fn rustup_bin_is_appended_when_path_has_no_cargo() {
    let temp = tempfile::tempdir().unwrap();
    let system = temp.path().join("system");
    fs::create_dir_all(&system).unwrap();
    let path = std::env::join_paths([&system]).unwrap();

    let cargo_home = temp.path().join("cargo-home");
    let bin = cargo_bin(&cargo_home);
    assert_eq!(
        path_with_cargo(Some(&path), Some(cargo_home.as_os_str()), None),
        Some(std::env::join_paths([&system, &bin]).unwrap())
    );
    assert_eq!(
        path_with_cargo(None, Some(cargo_home.as_os_str()), None),
        Some(std::env::join_paths([&bin]).unwrap())
    );

    let home = temp.path().join("home");
    let default_bin = cargo_bin(&home.join(".cargo"));
    assert_eq!(
        path_with_cargo(Some(&path), None, Some(&home)),
        Some(std::env::join_paths([&system, &default_bin]).unwrap())
    );
}

#[test]
fn path_is_kept_when_it_finds_cargo_or_rustup_has_none() {
    let temp = tempfile::tempdir().unwrap();
    let cargo_home = temp.path().join("cargo-home");
    let bin = cargo_bin(&cargo_home);
    let home = temp.path().join("home");
    cargo_bin(&home.join(".cargo"));
    let path = std::env::join_paths([&bin]).unwrap();
    assert_eq!(path_with_cargo(Some(&path), None, Some(&home)), None);

    let empty = temp.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let path = std::env::join_paths([&empty]).unwrap();
    // `CARGO_HOME` wins over the home directory, as it does for Rustup.
    assert_eq!(path_with_cargo(Some(&path), Some(empty.as_os_str()), Some(&home)), None);
    assert_eq!(path_with_cargo(Some(&path), None, None), None);
}
