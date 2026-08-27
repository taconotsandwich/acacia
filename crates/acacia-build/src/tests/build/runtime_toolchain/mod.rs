use super::*;

#[test]
fn linux_cross_tool_resolver_accepts_both_common_prefixes() {
    for prefix in ["x86_64-linux-gnu", "x86_64-unknown-linux-gnu"] {
        let temp = tempfile::tempdir().unwrap();
        let tool = temp.path().join(format!("{prefix}-gcc"));
        write_executable(&tool);

        assert_eq!(
            find_linux_cross_tool("gcc", [temp.path().to_path_buf()]),
            Some(tool)
        );
    }
}

#[test]
fn linux_cross_tool_resolver_rejects_missing_tools() {
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(
        find_linux_cross_tool("gcc", [temp.path().to_path_buf()]),
        None
    );
}

#[test]
fn linux_cross_defaults_use_bfd_and_enable_pkg_config() {
    let mut command = std::process::Command::new("cargo");
    apply_linux_cross_defaults(&mut command, None, None);

    let env: std::collections::HashMap<_, _> = command
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.map(ToOwned::to_owned)))
        .collect();
    assert_eq!(
        env.get(std::ffi::OsStr::new(
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"
        )),
        Some(&Some(std::ffi::OsString::from("-C link-arg=-fuse-ld=bfd")))
    );
    assert_eq!(
        env.get(std::ffi::OsStr::new("PKG_CONFIG_ALLOW_CROSS")),
        Some(&Some(std::ffi::OsString::from("1")))
    );
}

#[test]
fn linux_cross_defaults_preserve_explicit_overrides() {
    let mut command = std::process::Command::new("cargo");
    apply_linux_cross_defaults(
        &mut command,
        Some(std::ffi::OsString::from("custom-rustflags")),
        Some(std::ffi::OsString::from("0")),
    );

    assert_eq!(command.get_envs().count(), 0);
}

/// Cross-tool resolution requires an executable mode bit, so a fixture tool
/// has to be written as one rather than as an empty regular file.
fn write_executable(path: &std::path::Path) {
    std::fs::write(path, []).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
