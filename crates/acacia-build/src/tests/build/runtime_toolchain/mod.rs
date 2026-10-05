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

#[test]
fn web_archiver_default_uses_the_toolchain_llvm_ar() {
    let mut command = std::process::Command::new("cargo");
    apply_web_archiver_default(
        &mut command,
        None,
        Some(PathBuf::from("/toolchain/llvm-ar")),
    );

    let env: Vec<_> = command.get_envs().collect();
    assert_eq!(
        env,
        [(
            std::ffi::OsStr::new("TARGET_AR"),
            Some(std::ffi::OsStr::new("/toolchain/llvm-ar"))
        )]
    );
}

#[test]
fn web_archiver_default_preserves_an_inherited_archiver_and_a_missing_one() {
    let mut command = std::process::Command::new("cargo");
    apply_web_archiver_default(
        &mut command,
        Some(std::ffi::OsString::from("/custom/ar")),
        Some(PathBuf::from("/toolchain/llvm-ar")),
    );
    apply_web_archiver_default(&mut command, None, None);

    assert_eq!(command.get_envs().count(), 0);
}

#[test]
fn llvm_ar_is_found_beside_the_host_target_libdir() {
    let temp = tempfile::tempdir().unwrap();
    let host = temp.path().join("lib/rustlib/host");
    std::fs::create_dir_all(host.join("lib")).unwrap();
    let libdir = host.join("lib");
    let libdir = libdir.to_str().unwrap();
    assert_eq!(llvm_ar_beside_target_libdir(libdir), None);

    std::fs::create_dir_all(host.join("bin")).unwrap();
    let llvm_ar = host
        .join("bin")
        .join(format!("llvm-ar{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&llvm_ar, []).unwrap();
    assert_eq!(llvm_ar_beside_target_libdir(libdir), Some(llvm_ar));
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

#[test]
fn ios_native_dependencies_use_the_bundle_deployment_target() {
    for target in [TargetPlatform::Ios, TargetPlatform::IosSimulator] {
        let mut command = std::process::Command::new("cargo");
        command.env("IPHONEOS_DEPLOYMENT_TARGET", "27.0");
        configure_runtime_build_env(target, target.fixed_rust_target().unwrap(), &mut command)
            .unwrap();
        let minimum = command
            .get_envs()
            .find(|(key, _)| *key == "IPHONEOS_DEPLOYMENT_TARGET")
            .unwrap()
            .1;
        assert_eq!(
            minimum,
            Some(std::ffi::OsStr::new(crate::platform::IOS_DEPLOYMENT_TARGET))
        );
    }
}
