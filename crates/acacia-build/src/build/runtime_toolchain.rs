use std::path::{Path, PathBuf};

use crate::platform::TargetPlatform;

use super::CliError;

pub(super) fn configure_runtime_build_env(
    target: TargetPlatform,
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    match target {
        TargetPlatform::Android => configure_android_runtime_build_env(command),
        TargetPlatform::Windows
            if windows_gnu_cross_toolchain_required(
                target.rust_target(),
                std::env::consts::OS,
                host_rust_target_environment(),
            ) =>
        {
            configure_windows_runtime_build_env(command)
        }
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu => configure_linux_runtime_build_env(command),
        _ => Ok(()),
    }
}

pub(super) fn windows_gnu_cross_toolchain_required(
    target_triple: &str,
    host_os: &str,
    host_environment: &str,
) -> bool {
    target_triple.ends_with("-windows-gnu") && (host_os != "windows" || host_environment != "gnu")
}

fn host_rust_target_environment() -> &'static str {
    if cfg!(target_env = "msvc") {
        "msvc"
    } else if cfg!(target_env = "gnu") {
        "gnu"
    } else {
        ""
    }
}

/// Wire a GNU Linux cross toolchain into runtime builds made from a non-Linux host.
fn configure_linux_runtime_build_env(command: &mut std::process::Command) -> Result<(), CliError> {
    if cfg!(target_os = "linux") {
        return Ok(());
    }

    let gcc = resolve_linux_cross_tool("gcc")?;
    let gxx = resolve_linux_cross_tool("g++")?;
    let ar = resolve_linux_cross_tool("ar")?;
    command.env("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER", &gcc);
    command.env("CC_x86_64_unknown_linux_gnu", &gcc);
    command.env("CXX_x86_64_unknown_linux_gnu", &gxx);
    command.env("AR_x86_64_unknown_linux_gnu", &ar);
    apply_linux_cross_defaults(
        command,
        std::env::var_os("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"),
        std::env::var_os("PKG_CONFIG_ALLOW_CROSS"),
    );
    Ok(())
}

fn apply_linux_cross_defaults(
    command: &mut std::process::Command,
    inherited_rustflags: Option<std::ffi::OsString>,
    inherited_pkg_config_allow_cross: Option<std::ffi::OsString>,
) {
    if inherited_rustflags.is_none() {
        // The workspace's native Linux default uses mold. A GNU cross compiler
        // on macOS does not ship a target-prefixed mold executable, while bfd is
        // part of the required cross toolchain.
        command.env(
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
            "-C link-arg=-fuse-ld=bfd",
        );
    }
    if inherited_pkg_config_allow_cross.is_none() {
        command.env("PKG_CONFIG_ALLOW_CROSS", "1");
    }
}

fn resolve_linux_cross_tool(tool: &str) -> Result<PathBuf, CliError> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    for extra in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/opt/homebrew/opt/x86_64-unknown-linux-gnu/bin",
        "/usr/local/opt/x86_64-unknown-linux-gnu/bin",
        "/usr/bin",
    ] {
        dirs.push(PathBuf::from(extra));
    }

    if let Some(path) = find_linux_cross_tool(tool, dirs) {
        return Ok(path);
    }

    let names = linux_cross_tool_names(tool);
    Err(CliError::Other(format!(
        "Linux cross-build requires a GNU x86_64 toolchain: neither `{}` nor `{}` was found. On macOS, install it with `brew tap messense/macos-cross-toolchains` followed by `brew install messense/macos-cross-toolchains/x86_64-unknown-linux-gnu`.",
        names[0], names[1]
    )))
}

fn find_linux_cross_tool(tool: &str, dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let names = linux_cross_tool_names(tool);
    dirs.into_iter().find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

fn linux_cross_tool_names(tool: &str) -> [String; 2] {
    [
        format!("x86_64-linux-gnu-{tool}"),
        format!("x86_64-unknown-linux-gnu-{tool}"),
    ]
}

/// Wire the Android NDK cross toolchain into the runtime `cargo build`.
fn configure_android_runtime_build_env(
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    let ndk = resolve_android_ndk().ok_or_else(|| {
        CliError::Other(
            "Android build requires the Android NDK. Set ANDROID_NDK_HOME or install an NDK under ANDROID_HOME/ndk.".to_string(),
        )
    })?;
    let bin_dir = android_prebuilt_bin_dir(&ndk).ok_or_else(|| {
        CliError::Other(format!(
            "Android NDK at {} does not contain an LLVM prebuilt toolchain",
            ndk.display()
        ))
    })?;
    let clang = bin_dir.join("aarch64-linux-android26-clang");
    let clangxx = bin_dir.join("aarch64-linux-android26-clang++");
    let ar = bin_dir.join("llvm-ar");
    for tool in [&clang, &clangxx, &ar] {
        if !tool.exists() {
            return Err(CliError::Other(format!(
                "Android NDK is missing {}",
                tool.display()
            )));
        }
    }

    command.env("ANDROID_NDK_HOME", &ndk);
    command.env("CC_aarch64_linux_android", &clang);
    // C++ deps (oboe audio backend, meshopt) compile through the `cc` crate,
    // which needs the C++ driver explicitly. Without `CXX_*` cc-rs falls back to
    // the GNU-style name `aarch64-linux-android-clang++`, which the NDK does not
    // ship (its drivers carry the API-level suffix, e.g. `...android26-clang++`),
    // so the C++ sources fail to compile.
    command.env("CXX_aarch64_linux_android", &clangxx);
    command.env("AR_aarch64_linux_android", &ar);
    command.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &clang);
    Ok(())
}

/// Wire the MinGW-w64 cross toolchain into the runtime `cargo build` for the
/// `x86_64-pc-windows-gnu` target.
///
/// Cross-linking a Windows binary from a Unix host needs MinGW-w64's GCC as the
/// Rust linker, and the same driver as the C/C++ compiler for the `cc`-built
/// native deps (meshopt, etc.). Absolute paths are resolved so the build works
/// even when the caller's PATH omits the toolchain directory (the editor invokes
/// the CLI with a controlled PATH).
fn configure_windows_runtime_build_env(
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    let gcc = resolve_mingw_tool("x86_64-w64-mingw32-gcc")?;
    let gxx = resolve_mingw_tool("x86_64-w64-mingw32-g++")?;
    let ar = resolve_mingw_tool("x86_64-w64-mingw32-ar")?;
    command.env("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", &gcc);
    command.env("CC_x86_64_pc_windows_gnu", &gcc);
    command.env("CXX_x86_64_pc_windows_gnu", &gxx);
    command.env("AR_x86_64_pc_windows_gnu", &ar);
    Ok(())
}

/// Resolve an absolute path to a MinGW-w64 cross tool (e.g.
/// `x86_64-w64-mingw32-gcc`). Searches `PATH` plus the common Homebrew bin
/// directories, so a Windows cross-build works even when the caller's PATH omits
/// Homebrew (the editor invokes the CLI with a controlled PATH).
fn resolve_mingw_tool(name: &str) -> Result<PathBuf, CliError> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        dirs.push(PathBuf::from(extra));
    }
    dirs.into_iter()
        .flat_map(|dir| [dir.join(name), dir.join(format!("{name}.exe"))])
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| {
            CliError::Other(format!(
                "Windows cross-build requires the MinGW-w64 toolchain: `{name}` was not found on PATH or in the common Homebrew bin directories. Install it with `brew install mingw-w64`."
            ))
        })
}

/// Extra `PATH` entries the NativeAOT `dotnet publish` needs for `target`.
///
/// On Android this is the NDK's LLVM `bin` directory: ILC shells out to
/// `clang` as the linker, and it must be the bionic cross-compiler rather than
/// any host clang earlier on `PATH`. Empty for every other target.
pub(super) fn nativeaot_toolchain_path_prepends(
    target: TargetPlatform,
) -> Result<Vec<PathBuf>, CliError> {
    if target != TargetPlatform::Android {
        return Ok(Vec::new());
    }

    let ndk = resolve_android_ndk().ok_or_else(|| {
        CliError::Other(
            "Android build requires the Android NDK. Set ANDROID_NDK_HOME or install an NDK under ANDROID_HOME/ndk.".to_string(),
        )
    })?;
    let bin_dir = android_prebuilt_bin_dir(&ndk).ok_or_else(|| {
        CliError::Other(format!(
            "Android NDK at {} does not contain an LLVM prebuilt toolchain",
            ndk.display()
        ))
    })?;
    Ok(vec![bin_dir])
}

fn resolve_android_ndk() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("ANDROID_NDK_HOME") {
        let path = PathBuf::from(value);
        if path.exists() {
            return Some(path);
        }
    }

    let mut sdk_roots = Vec::new();
    if let Some(value) = std::env::var_os("ANDROID_HOME") {
        sdk_roots.push(PathBuf::from(value));
    }
    if let Some(value) = std::env::var_os("ANDROID_SDK_ROOT") {
        sdk_roots.push(PathBuf::from(value));
    }
    if let Some(home) = std::env::var_os("HOME") {
        sdk_roots.push(PathBuf::from(home).join("Library/Android/sdk"));
    }

    for sdk in sdk_roots {
        let ndk_dir = sdk.join("ndk");
        if !ndk_dir.exists() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&ndk_dir) else {
            continue;
        };
        let best = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .max_by(|a, b| ndk_version_key(a).cmp(&ndk_version_key(b)));
        if let Some(path) = best {
            return Some(path);
        }
    }

    None
}

/// Sort key for an NDK version directory name like `26.1.10909125`: the dotted
/// numeric components. A plain lexicographic sort orders `9.x` after `26.x`
/// (because '9' > '2'); comparing the parsed numbers picks the genuinely-highest
/// version. Non-numeric or missing components compare as 0.
fn ndk_version_key(path: &Path) -> Vec<u64> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| {
            name.split('.')
                .map(|part| part.parse::<u64>().unwrap_or(0))
                .collect()
        })
        .unwrap_or_default()
}

fn android_prebuilt_bin_dir(ndk: &Path) -> Option<PathBuf> {
    let prebuilt = ndk.join("toolchains/llvm/prebuilt");
    let entries = std::fs::read_dir(prebuilt).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.pop().map(|path| path.join("bin"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_cross_tool_resolver_accepts_both_common_prefixes() {
        for prefix in ["x86_64-linux-gnu", "x86_64-unknown-linux-gnu"] {
            let temp = tempfile::tempdir().unwrap();
            let tool = temp.path().join(format!("{prefix}-gcc"));
            std::fs::write(&tool, []).unwrap();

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
}
