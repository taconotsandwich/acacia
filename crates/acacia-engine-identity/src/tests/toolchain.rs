use super::*;

fn value(command: &Command) -> Option<&OsStr> {
    command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new("RUSTUP_TOOLCHAIN"))
        .and_then(|(_, value)| value)
}

#[test]
fn reads_modern_and_legacy_pins() {
    for (name, contents, expected) in [
        (
            "rust-toolchain.toml",
            "[toolchain]\nchannel = '1.99.0'\nprofile = 'minimal'\ncomponents = ['rust-src']\n",
            "1.99.0",
        ),
        (
            "rust-toolchain",
            "  nightly-2026-10-01\r\n",
            "nightly-2026-10-01",
        ),
        (
            "rust-toolchain",
            "[toolchain]\nchannel = 'stable'\n",
            "stable",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join(name), contents).unwrap();
        let mut command = Command::new("cargo");
        configure_with_environment(&mut command, temp.path(), false).unwrap();
        assert_eq!(value(&command), Some(OsStr::new(expected)));
    }
}

#[test]
fn legacy_pin_has_rustups_precedence_over_toml() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("rust-toolchain"), "stable\n").unwrap();
    fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = 'nightly'\n",
    )
    .unwrap();
    let mut command = Command::new("cargo");
    configure_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), Some(OsStr::new("stable")));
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
    for contents in [
        "invalid TOML",
        "[toolchain]\ncomponents = []\n",
        "[toolchain]\nchannel = ''\n",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("rust-toolchain.toml");
        fs::write(&path, contents).unwrap();
        let mut command = Command::new("cargo");
        let error = configure_with_environment(&mut command, temp.path(), false).unwrap_err();
        assert!(error.contains(&path.display().to_string()));
        assert_eq!(value(&command), None);
    }
}
