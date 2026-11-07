use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::super::AndroidNdkExecutableIdentities;
use super::{
    AndroidToolchainOwner, CapabilityProbeFacts, ConcreteProbeResult,
    toolchain::{
        ANDROID_RUST_TARGET, HostProbeSystem, ProbeIssue, ProbeSystem, canonical_directory,
        canonical_file, find_path_tool, observed_executable_identity, resolve_rust_target,
        run_required,
    },
};
use crate::executable_artifact::ExecutableFileIdentity;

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

/// The adb the Android target-device runner reaches through its PATH: the SDK's
/// own platform-tools copy, with the SDK resolved as the build toolchain does.
pub(super) fn android_adb(system: &impl ProbeSystem) -> Result<ExecutableFileIdentity, ProbeIssue> {
    let sdk_root = resolve_android_sdk(system)?;
    let platform_tools = canonical_directory(
        system,
        &sdk_root.join("platform-tools"),
        "Android SDK platform-tools",
    )?;
    let adb = required_binary(system, &platform_tools, "adb", "Android SDK platform-tools")?;
    observed_executable_identity(system, &adb, "Android SDK adb")
}

fn resolve_android_sdk(system: &impl ProbeSystem) -> Result<PathBuf, ProbeIssue> {
    for variable in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(value) = system.var_os(variable) {
            return configured_directory(system, variable, value, "Android SDK");
        }
    }
    let conventional = conventional_android_sdk(system);
    if let Ok(candidate) = &conventional
        && system.is_dir(candidate)
    {
        return canonical_directory(system, candidate, "Android SDK");
    }
    if let Some(sdk_root) = path_adb_android_sdk(system)? {
        return Ok(sdk_root);
    }
    let candidate = conventional?;
    Err(ProbeIssue::unavailable(format!(
        "Android SDK was not found at {} or as the SDK of an `adb` on PATH",
        candidate.display()
    )))
}

/// The SDK that installed the `adb` on PATH as its `platform-tools/adb`,
/// following links. An `adb` packaged on its own, such as a distribution or
/// Homebrew package, has no SDK `licenses` beside its `platform-tools` and
/// names no SDK.
fn path_adb_android_sdk(system: &impl ProbeSystem) -> Result<Option<PathBuf>, ProbeIssue> {
    let Some(adb) = find_path_tool(system, "adb")? else {
        return Ok(None);
    };
    let adb = canonical_file(system, &adb, "PATH adb")?;
    let Some(sdk_root) = adb
        .parent()
        .filter(|directory| directory.ends_with("platform-tools"))
        .and_then(Path::parent)
    else {
        return Ok(None);
    };
    Ok(system
        .is_dir(&sdk_root.join("licenses"))
        .then(|| sdk_root.to_path_buf()))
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
    let [
        target_clang_wrapper,
        target_clangxx_wrapper,
        clang_driver,
        clangxx_driver,
        lld_linker,
        llvm_ar,
    ] = identities.try_into().map_err(|_| {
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
#[path = "../../../tests/contract/execution/probes/android/mod.rs"]
mod tests;
