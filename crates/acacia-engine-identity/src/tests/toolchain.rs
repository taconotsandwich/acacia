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
    pin_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), Some(OsStr::new("1.99.0")));
}

#[test]
fn a_pin_without_the_toml_extension_is_not_read() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("rust-toolchain"), "stable\n").unwrap();
    let mut command = Command::new("cargo");
    pin_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), None);

    fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = 'nightly'\n",
    )
    .unwrap();
    pin_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), Some(OsStr::new("nightly")));
}

#[test]
fn caller_and_command_overrides_skip_reading_the_pin() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("rust-toolchain.toml"), "invalid TOML").unwrap();
    let mut inherited = Command::new("cargo");
    pin_with_environment(&mut inherited, temp.path(), true).unwrap();
    assert_eq!(inherited.get_envs().count(), 0);
    for override_value in [Some("nightly"), Some(""), None] {
        let mut command = Command::new("cargo");
        if let Some(value) = override_value {
            command.env("RUSTUP_TOOLCHAIN", value);
        } else {
            command.env_remove("RUSTUP_TOOLCHAIN");
        }
        pin_with_environment(&mut command, temp.path(), false).unwrap();
        assert_eq!(value(&command), override_value.map(OsStr::new));
        assert_eq!(command.get_envs().count(), 1);
    }
}

#[test]
fn missing_pin_leaves_the_command_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new("cargo");
    command.env("EXISTING", "value");
    pin_with_environment(&mut command, temp.path(), false).unwrap();
    assert_eq!(value(&command), None);
    assert_eq!(command.get_envs().count(), 1);
}

#[test]
fn invalid_pins_report_the_source_path() {
    let parse_temp = tempfile::tempdir().unwrap();
    let parse_path = parse_temp.path().join("rust-toolchain.toml");
    fs::write(&parse_path, "invalid TOML").unwrap();
    let mut command = Command::new("cargo");
    let error = pin_with_environment(&mut command, parse_temp.path(), false).unwrap_err();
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
        let error = pin_with_environment(&mut command, temp.path(), false).unwrap_err();
        assert!(
            matches!(error, ToolchainError::MissingChannel { path: ref error_path } if error_path == &path),
            "expected MissingChannel for {}, got {error}",
            path.display()
        );
        assert_eq!(value(&command), None);
    }
}

#[test]
fn a_build_assembles_with_the_shipped_nasm_unless_another_is_named() {
    let temp = tempfile::tempdir().unwrap();
    let shipped = temp.path().join("nasm");
    let named = |command: &Command| -> Vec<(OsString, Option<OsString>)> {
        command
            .get_envs()
            .map(|(key, value)| (key.into(), value.map(OsString::from)))
            .collect()
    };

    // An install for another processor has no such file.
    for absent in [None, Some(shipped.clone())] {
        let mut command = Command::new("cargo");
        use_nasm_with_environment(&mut command, absent, false);
        assert_eq!(named(&command), []);
    }

    fs::write(&shipped, "").unwrap();
    let mut command = Command::new("cargo");
    use_nasm_with_environment(&mut command, Some(shipped.clone()), false);
    assert_eq!(
        named(&command),
        [("NASM".into(), Some(shipped.clone().into_os_string()))]
    );

    let mut inherited = Command::new("cargo");
    use_nasm_with_environment(&mut inherited, Some(shipped.clone()), true);
    assert_eq!(named(&inherited), []);

    let mut own = Command::new("cargo");
    own.env("NASM", "/own/nasm");
    use_nasm_with_environment(&mut own, Some(shipped), false);
    assert_eq!(named(&own), [("NASM".into(), Some("/own/nasm".into()))]);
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

#[test]
fn linux_builds_link_the_system_libraries_by_file_name() {
    assert_eq!(
        system_library_settings("linux", "x86_64"),
        [
            r#"target.x86_64-unknown-linux-gnu.alsa.rustc-link-lib=["dylib:+verbatim=libasound.so.2"]"#,
            r#"target.x86_64-unknown-linux-gnu.libudev.rustc-link-lib=["dylib:+verbatim=libudev.so.1"]"#,
        ]
    );
    assert_eq!(
        system_library_settings("linux", "aarch64")[0],
        r#"target.aarch64-unknown-linux-gnu.alsa.rustc-link-lib=["dylib:+verbatim=libasound.so.2"]"#
    );
    for os in ["macos", "windows"] {
        assert!(system_library_settings(os, "x86_64").is_empty(), "{os}");
    }
}

#[test]
fn a_configured_command_carries_the_settings_of_its_host() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new("cargo");
    command.arg("build");
    configure(&mut command, temp.path()).unwrap();
    let settings = system_library_settings(std::env::consts::OS, std::env::consts::ARCH);
    let expected: Vec<&OsStr> = std::iter::once(OsStr::new("build"))
        .chain(
            settings
                .iter()
                .flat_map(|setting| [OsStr::new("--config"), OsStr::new(setting)]),
        )
        .collect();
    assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
}

#[test]
fn a_pinned_command_takes_no_cargo_settings() {
    let temp = tempfile::tempdir().unwrap();
    let mut command = Command::new("rustc");
    command.arg("-vV");
    pin(&mut command, temp.path()).unwrap();
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["-vV"]);
}
