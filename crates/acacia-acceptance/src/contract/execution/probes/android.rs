use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::super::AndroidNdkExecutableIdentities;
use super::{
    toolchain::{
        canonical_directory, observed_executable_identity, resolve_rust_target, run_required,
        HostProbeSystem, ProbeIssue, ProbeSystem, ANDROID_RUST_TARGET,
    },
    AndroidToolchainOwner, CapabilityProbeFacts, ConcreteProbeResult,
};

pub(super) fn android_toolchain_probe() -> ConcreteProbeResult<AndroidToolchainOwner> {
    android_toolchain_probe_with(&HostProbeSystem)
}

fn android_toolchain_probe_with(
    system: &impl ProbeSystem,
) -> ConcreteProbeResult<AndroidToolchainOwner> {
    match inspect_android_toolchain(system) {
        Ok((facts, owner)) => ConcreteProbeResult::Available { facts, owner },
        Err(ProbeIssue::Unavailable(reason)) => ConcreteProbeResult::Unavailable { reason },
        Err(ProbeIssue::Failed(reason)) => ConcreteProbeResult::Failed { reason },
    }
}

fn inspect_android_toolchain(
    system: &impl ProbeSystem,
) -> Result<(CapabilityProbeFacts, AndroidToolchainOwner), ProbeIssue> {
    let sdk_root = resolve_android_sdk(system)?;
    let ndk_root = resolve_android_ndk(system, &sdk_root)?;
    let ndk_bin = resolve_ndk_bin(system, &ndk_root)?;
    let ndk_tools = verify_ndk_tools(system, &ndk_bin)?;
    let rust = resolve_rust_target(system, ANDROID_RUST_TARGET)?;
    let rustc_path = rust.rustc.canonical_path().to_path_buf();
    let owner = AndroidToolchainOwner::from_observed(
        sdk_root.clone(),
        ndk_root.clone(),
        ndk_bin,
        rust.rustc,
        rust.cargo,
        ndk_tools,
        rust.target_libdir,
    )
    .map_err(|reason| {
        ProbeIssue::failed(format!(
            "Android toolchain owner could not be retained: {reason}"
        ))
    })?;
    let facts = CapabilityProbeFacts::AndroidToolchain {
        sdk_root,
        ndk_root,
        rustc_path,
        target: ANDROID_RUST_TARGET.to_owned(),
    };
    Ok((facts, owner))
}

fn resolve_android_sdk(system: &impl ProbeSystem) -> Result<PathBuf, ProbeIssue> {
    for variable in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(value) = system.var_os(variable) {
            return configured_directory(system, variable, value, "Android SDK");
        }
    }
    let candidate = conventional_android_sdk(system)?;
    if !system.is_dir(&candidate) {
        return Err(ProbeIssue::unavailable(format!(
            "Android SDK was not found at {}",
            candidate.display()
        )));
    }
    canonical_directory(system, &candidate, "Android SDK")
}

fn conventional_android_sdk(system: &impl ProbeSystem) -> Result<PathBuf, ProbeIssue> {
    let (variable, suffix) = match system.host_os() {
        "macos" => ("HOME", Path::new("Library/Android/sdk")),
        "linux" => ("HOME", Path::new("Android/Sdk")),
        "windows" => ("LOCALAPPDATA", Path::new("Android/Sdk")),
        operating_system => {
            return Err(ProbeIssue::unavailable(format!(
                "Android SDK has no conventional path on host OS `{operating_system}`"
            )));
        }
    };
    let Some(root) = system.var_os(variable) else {
        return Err(ProbeIssue::unavailable(format!(
            "Android SDK was not configured and {variable} is unavailable"
        )));
    };
    absolute_candidate(system, PathBuf::from(root).join(suffix))
}

fn resolve_android_ndk(system: &impl ProbeSystem, sdk_root: &Path) -> Result<PathBuf, ProbeIssue> {
    if let Some(value) = system.var_os("ANDROID_NDK_HOME") {
        return configured_directory(system, "ANDROID_NDK_HOME", value, "Android NDK");
    }
    let ndk_directory = sdk_root.join("ndk");
    if !system.is_dir(&ndk_directory) {
        return Err(ProbeIssue::unavailable(format!(
            "Android SDK `{}` has no installed NDK directory",
            sdk_root.display()
        )));
    }
    let mut candidates = system
        .read_dir(&ndk_directory)
        .map_err(|error| {
            ProbeIssue::failed(format!(
                "Android NDK inventory `{}` could not be read: {error}",
                ndk_directory.display()
            ))
        })?
        .into_iter()
        .filter(|path| system.is_dir(path))
        .filter_map(|path| ndk_version_key(&path).map(|version| (version, path)))
        .collect::<Vec<_>>();
    candidates.sort();
    let Some((_, candidate)) = candidates.pop() else {
        return Err(ProbeIssue::unavailable(format!(
            "Android SDK `{}` has no installed NDK version",
            sdk_root.display()
        )));
    };
    canonical_directory(system, &candidate, "Android NDK")
}

fn resolve_ndk_bin(system: &impl ProbeSystem, ndk_root: &Path) -> Result<PathBuf, ProbeIssue> {
    let prebuilt = ndk_root.join("toolchains/llvm/prebuilt");
    if !system.is_dir(&prebuilt) {
        return Err(ProbeIssue::failed(format!(
            "Android NDK `{}` has no LLVM prebuilt directory",
            ndk_root.display()
        )));
    }
    let host_tag = android_ndk_host_tag(system)?;
    let mut available = system
        .read_dir(&prebuilt)
        .map_err(|error| {
            ProbeIssue::failed(format!(
                "Android NDK prebuilt inventory `{}` could not be read: {error}",
                prebuilt.display()
            ))
        })?
        .into_iter()
        .filter(|path| system.is_dir(path))
        .collect::<Vec<_>>();
    available.sort();
    if available.is_empty() {
        return Err(ProbeIssue::failed(format!(
            "Android NDK `{}` contains no LLVM host prebuilt",
            ndk_root.display()
        )));
    }

    let host_prebuilt = prebuilt.join(host_tag);
    if !available.contains(&host_prebuilt) {
        let available_tags = available
            .iter()
            .map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            })
            .collect::<Vec<_>>();
        return Err(ProbeIssue::unavailable(format!(
            "Android NDK `{}` has no `{host_tag}` host prebuilt; available host tags: {}",
            ndk_root.display(),
            available_tags.join(", ")
        )));
    }

    let extras = available
        .iter()
        .filter(|path| *path != &host_prebuilt)
        .map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        })
        .collect::<Vec<_>>();
    if !extras.is_empty() {
        return Err(ProbeIssue::failed(format!(
            "Android NDK `{}` has ambiguous LLVM host prebuilts: retained `{host_tag}`, extra {}",
            ndk_root.display(),
            extras.join(", ")
        )));
    }

    canonical_directory(system, &host_prebuilt.join("bin"), "Android NDK LLVM bin")
}

fn android_ndk_host_tag(system: &impl ProbeSystem) -> Result<&'static str, ProbeIssue> {
    match (system.host_os(), system.host_arch()) {
        ("macos", "aarch64") => Ok("darwin-x86_64"),
        ("linux", "x86_64") => Ok("linux-x86_64"),
        ("windows", "x86_64") => Ok("windows-x86_64"),
        (operating_system, architecture) => Err(ProbeIssue::unavailable(format!(
            "Android NDK has no qualified host prebuilt for `{operating_system}-{architecture}`"
        ))),
    }
}

fn verify_ndk_tools(
    system: &impl ProbeSystem,
    ndk_bin: &Path,
) -> Result<AndroidNdkExecutableIdentities, ProbeIssue> {
    let mut identities = Vec::new();
    for name in [
        "aarch64-linux-android26-clang",
        "aarch64-linux-android26-clang++",
        "clang",
        "clang++",
        "ld.lld",
        "llvm-ar",
    ] {
        let tool = required_binary(system, ndk_bin, name, "Android NDK")?;
        run_required(
            system,
            &tool,
            &["--version"],
            &format!("Android NDK tool `{name}` probe"),
        )?;
        identities.push(observed_executable_identity(
            system,
            &tool,
            &format!("Android NDK tool `{name}`"),
        )?);
    }
    let [target_clang_wrapper, target_clangxx_wrapper, clang_driver, clangxx_driver, lld_linker, llvm_ar] =
        identities.try_into().map_err(|_| {
            ProbeIssue::failed("Android NDK probe did not retain exactly six executable identities")
        })?;
    Ok(AndroidNdkExecutableIdentities::new(
        target_clang_wrapper,
        target_clangxx_wrapper,
        clang_driver,
        clangxx_driver,
        lld_linker,
        llvm_ar,
    ))
}

fn configured_directory(
    system: &impl ProbeSystem,
    variable: &str,
    value: OsString,
    label: &str,
) -> Result<PathBuf, ProbeIssue> {
    if value.is_empty() {
        return Err(ProbeIssue::failed(format!("{variable} is empty")));
    }
    let candidate = absolute_candidate(system, PathBuf::from(value))?;
    if !system.is_dir(&candidate) {
        return Err(ProbeIssue::failed(format!(
            "{variable} points at `{}`, which is not a directory",
            candidate.display()
        )));
    }
    canonical_directory(system, &candidate, label)
}

fn absolute_candidate(
    system: &impl ProbeSystem,
    candidate: PathBuf,
) -> Result<PathBuf, ProbeIssue> {
    if candidate.is_absolute() {
        Ok(candidate)
    } else {
        system
            .current_dir()
            .map(|current| current.join(candidate))
            .map_err(|error| {
                ProbeIssue::failed(format!(
                    "current directory could not resolve toolchain path: {error}"
                ))
            })
    }
}

fn required_binary(
    system: &impl ProbeSystem,
    directory: &Path,
    name: &str,
    owner: &str,
) -> Result<PathBuf, ProbeIssue> {
    for candidate in [
        directory.join(name),
        directory.join(format!("{name}.exe")),
        directory.join(format!("{name}.cmd")),
    ] {
        if system.is_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(ProbeIssue::failed(format!(
        "{owner} `{}` is missing required tool `{name}`",
        directory.display()
    )))
}

fn ndk_version_key(path: &Path) -> Option<Vec<u64>> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| {
            name.split('.')
                .map(str::parse::<u64>)
                .collect::<Result<Vec<_>, _>>()
                .ok()
        })
}

#[cfg(test)]
mod tests {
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
}
