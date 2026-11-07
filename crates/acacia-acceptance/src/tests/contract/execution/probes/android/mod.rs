use super::super::toolchain::test_support::TestProbeSystem;
use super::*;

fn binary(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn installed_android(label: &str) -> TestProbeSystem {
    let mut system = TestProbeSystem::new(label);
    let sdk = system.root().join("sdk");
    let ndk = sdk.join("ndk/26.1.10909125");
    let ndk_bin = ndk.join("toolchains/llvm/prebuilt/linux-x86_64/bin");
    let path = system.root().join("path");
    let sysroot = system.root().join("rust");
    let rustc_shim = path.join(binary("rustc"));
    let rustc = sysroot.join("bin").join(binary("rustc"));
    let cargo = sysroot.join("bin").join(binary("cargo"));
    let target_libdir = sysroot
        .join("lib/rustlib")
        .join(ANDROID_RUST_TARGET)
        .join("lib");
    system.set_var("ANDROID_HOME", sdk.clone().into_os_string());
    system.set_var(
        "JAVA_HOME",
        system
            .root()
            .join("deliberately-missing-jdk")
            .into_os_string(),
    );
    system.add_path_directory(path);
    for file in [
        ndk_bin.join(binary("aarch64-linux-android26-clang")),
        ndk_bin.join(binary("aarch64-linux-android26-clang++")),
        ndk_bin.join(binary("clang")),
        ndk_bin.join(binary("clang++")),
        ndk_bin.join(binary("ld.lld")),
        ndk_bin.join(binary("llvm-ar")),
        rustc_shim.clone(),
        rustc.clone(),
        cargo.clone(),
        target_libdir.join("libcore-reviewed.rlib"),
        target_libdir.join("libstd-reviewed.rlib"),
    ] {
        system.add_file(file);
    }
    for name in [
        "aarch64-linux-android26-clang",
        "aarch64-linux-android26-clang++",
        "clang",
        "clang++",
        "ld.lld",
        "llvm-ar",
    ] {
        system.command(
            ndk_bin.join(binary(name)),
            &["--version"],
            true,
            "reviewed\n",
            "",
        );
    }
    system.command(
        rustc_shim,
        &["--print", "sysroot"],
        true,
        &format!("{}\n", sysroot.display()),
        "",
    );
    system.command(rustc.clone(), &["-vV"], true, "rustc reviewed\n", "");
    system.command(
        rustc.clone(),
        &["--target", ANDROID_RUST_TARGET, "--print", "target-libdir"],
        true,
        &format!("{}\n", target_libdir.display()),
        "",
    );
    system.successful_target_compilation(rustc, ANDROID_RUST_TARGET);
    system.command(cargo, &["--version"], true, "cargo reviewed\n", "");
    system
}

#[test]
fn available_android_probe_retains_exact_roots_target_and_tools_without_java() {
    let system = installed_android("android-available");
    let ConcreteProbeResult::Available { facts, owner } = android_toolchain_probe_with(&system)
    else {
        panic!("complete Android toolchain must be available");
    };
    assert_eq!(
        facts,
        CapabilityProbeFacts::AndroidToolchain {
            sdk_root: system.root().join("sdk"),
            ndk_root: system.root().join("sdk/ndk/26.1.10909125"),
            rustc_path: system.root().join("rust/bin").join(binary("rustc")),
            target: ANDROID_RUST_TARGET.to_owned(),
        }
    );
    assert_eq!(
        owner.rustc_path(),
        system.root().join("rust/bin").join(binary("rustc"))
    );
    assert!(owner.ndk_bin().ends_with("linux-x86_64/bin"));
}

#[test]
fn absent_sdk_is_unavailable_but_explicit_bad_sdk_is_failed() {
    let absent = TestProbeSystem::new("android-sdk-absent");
    assert!(matches!(
        android_toolchain_probe_with(&absent),
        ConcreteProbeResult::Unavailable { .. }
    ));

    let mut configured = TestProbeSystem::new("android-sdk-bad");
    configured.set_var(
        "ANDROID_HOME",
        configured.root().join("missing-sdk").into_os_string(),
    );
    assert!(matches!(
        android_toolchain_probe_with(&configured),
        ConcreteProbeResult::Failed { .. }
    ));
}

#[test]
fn absent_ndk_is_unavailable_but_explicit_bad_ndk_is_failed() {
    let mut absent = installed_android("android-ndk-absent");
    absent.remove_dir_tree(&absent.root().join("sdk/ndk/26.1.10909125"));
    assert!(matches!(
        android_toolchain_probe_with(&absent),
        ConcreteProbeResult::Unavailable { .. }
    ));

    let mut configured = installed_android("android-ndk-bad");
    configured.set_var(
        "ANDROID_NDK_HOME",
        configured.root().join("missing-ndk").into_os_string(),
    );
    assert!(matches!(
        android_toolchain_probe_with(&configured),
        ConcreteProbeResult::Failed { .. }
    ));
}

#[test]
fn conventional_sdk_root_tracks_the_exact_host_os() {
    let mut linux = TestProbeSystem::new("android-sdk-linux");
    let linux_home = linux.root().join("home");
    let linux_sdk = linux_home.join("Android/Sdk");
    linux.set_var("HOME", linux_home.into_os_string());
    linux.add_dir(linux_sdk.clone());
    assert_eq!(resolve_android_sdk(&linux).unwrap(), linux_sdk);

    let mut macos = TestProbeSystem::new("android-sdk-macos");
    macos.set_host("macos", "aarch64");
    let macos_home = macos.root().join("home");
    let macos_sdk = macos_home.join("Library/Android/sdk");
    macos.set_var("HOME", macos_home.into_os_string());
    macos.add_dir(macos_sdk.clone());
    assert_eq!(resolve_android_sdk(&macos).unwrap(), macos_sdk);
}

#[test]
fn sdk_root_falls_back_to_the_sdk_that_installed_adb_on_path() {
    let mut system = TestProbeSystem::new("android-sdk-path-adb");
    let home = system.root().join("home");
    let sdk = system.root().join("tools/android-sdk");
    let bin = system.root().join("bin");
    system.set_var("HOME", home.clone().into_os_string());
    system.add_path_directory(bin.clone());
    system.add_file(sdk.join("platform-tools").join(binary("adb")));
    system.add_link(
        bin.join(binary("adb")),
        sdk.join("platform-tools").join(binary("adb")),
    );
    let ProbeIssue::Unavailable(reason) = resolve_android_sdk(&system).unwrap_err() else {
        panic!("an adb with no SDK licenses beside it must not name an SDK");
    };
    assert!(reason.contains("`adb` on PATH"));

    system.add_dir(sdk.join("licenses"));
    assert_eq!(resolve_android_sdk(&system).unwrap(), sdk);

    let conventional = home.join("Android/Sdk");
    system.add_dir(conventional.clone());
    assert_eq!(resolve_android_sdk(&system).unwrap(), conventional);
}

#[test]
fn ndk_inventory_accepts_only_numeric_versions() {
    assert_eq!(
        ndk_version_key(Path::new("/sdk/ndk/26.1.10909125")),
        Some(vec![26, 1, 10_909_125])
    );
    assert_eq!(ndk_version_key(Path::new("/sdk/ndk/latest")), None);
    assert_eq!(ndk_version_key(Path::new("/sdk/ndk/27-preview")), None);
}

#[test]
fn ndk_prebuilt_selection_rejects_ambiguous_extra_host_directories() {
    let mut system = installed_android("android-ndk-host");
    let prebuilt = system
        .root()
        .join("sdk/ndk/26.1.10909125/toolchains/llvm/prebuilt");
    system.add_dir(prebuilt.join("windows-x86_64/bin"));
    let ConcreteProbeResult::Failed { reason } = android_toolchain_probe_with(&system) else {
        panic!("multiple NDK host prebuilts must fail exact ownership");
    };
    assert!(reason.contains("ambiguous LLVM host prebuilts"));

    system.remove_dir_tree(&prebuilt.join("linux-x86_64"));
    assert!(matches!(
        android_toolchain_probe_with(&system),
        ConcreteProbeResult::Unavailable { .. }
    ));
}

#[test]
fn selected_ndk_missing_one_required_tool_is_failed() {
    let mut system = installed_android("android-partial-ndk");
    let tool = system
        .root()
        .join("sdk/ndk/26.1.10909125/toolchains/llvm/prebuilt/linux-x86_64/bin")
        .join(binary("llvm-ar"));
    system.remove_file(&tool);
    assert!(matches!(
        android_toolchain_probe_with(&system),
        ConcreteProbeResult::Failed { .. }
    ));
}

#[test]
fn corrupt_android_compile_metadata_is_failed() {
    let mut system = installed_android("android-corrupt-rust-metadata");
    let rustc = system.root().join("rust/bin").join(binary("rustc"));
    system.target_compilation(
        rustc,
        ANDROID_RUST_TARGET,
        true,
        b"not Rust metadata".to_vec(),
        "",
    );

    let ConcreteProbeResult::Failed { reason } = android_toolchain_probe_with(&system) else {
        panic!("corrupt Android Rust metadata must fail the toolchain probe");
    };
    assert!(reason.contains("invalid Rust metadata"));
}

#[test]
fn windows_ndk_command_wrappers_are_retained_as_executables() {
    let mut system = TestProbeSystem::new("android-windows-command-wrappers");
    let ndk_bin = system.root().join("ndk/bin");
    for (name, file_name) in [
        (
            "aarch64-linux-android26-clang",
            "aarch64-linux-android26-clang.cmd",
        ),
        (
            "aarch64-linux-android26-clang++",
            "aarch64-linux-android26-clang++.cmd",
        ),
        ("clang", "clang.exe"),
        ("clang++", "clang++.exe"),
        ("ld.lld", "ld.lld.exe"),
        ("llvm-ar", "llvm-ar.exe"),
    ] {
        let path = ndk_bin.join(file_name);
        system.add_file(path.clone());
        system.command(path, &["--version"], true, "reviewed\n", "");
        assert_eq!(
            required_binary(&system, &ndk_bin, name, "Android NDK").unwrap(),
            ndk_bin.join(file_name)
        );
    }
    let tools = verify_ndk_tools(&system, &ndk_bin).unwrap();
    assert_eq!(
        tools.target_clang_wrapper.canonical_path(),
        ndk_bin.join("aarch64-linux-android26-clang.cmd")
    );
    assert_eq!(
        tools.target_clangxx_wrapper.canonical_path(),
        ndk_bin.join("aarch64-linux-android26-clang++.cmd")
    );
    assert_eq!(
        tools.clang_driver.canonical_path(),
        ndk_bin.join("clang.exe")
    );
    assert_eq!(
        tools.clangxx_driver.canonical_path(),
        ndk_bin.join("clang++.exe")
    );
    assert_eq!(
        tools.lld_linker.canonical_path(),
        ndk_bin.join("ld.lld.exe")
    );
    assert_eq!(tools.llvm_ar.canonical_path(), ndk_bin.join("llvm-ar.exe"));
}
