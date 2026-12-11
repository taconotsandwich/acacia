use std::path::{Path, PathBuf};

use acacia_project::platform::{ANDROID_MIN_OS_VERSION, IOS_MIN_OS_VERSION};
use acacia_project::toolchain::resolve_mingw_tool;

use crate::platform::TargetPlatform;

use super::CliError;

pub(super) fn configure_runtime_build_env(
    target: TargetPlatform,
    target_triple: &str,
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    match target {
        TargetPlatform::Android => configure_android_runtime_build_env(command),
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            command.env("IPHONEOS_DEPLOYMENT_TARGET", IOS_MIN_OS_VERSION);
            Ok(())
        }
        TargetPlatform::Windows
            if windows_gnu_cross_toolchain_required(
                target_triple,
                std::env::consts::OS,
                host_rust_target_environment(),
            ) =>
        {
            configure_windows_runtime_build_env(command)
        }
        TargetPlatform::Linux | TargetPlatform::SteamOS | TargetPlatform::Fedora | TargetPlatform::Ubuntu => {
            configure_linux_runtime_build_env(command)
        }
        TargetPlatform::Web => {
            configure_web_runtime_build_env(command);
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn windows_gnu_cross_toolchain_required(target_triple: &str, host_os: &str, host_environment: &str) -> bool {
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

/// Archive the Web build's C dependencies with the Rust toolchain's `llvm-ar`.
///
/// For wasm32, cc-rs looks for `llvm-ar` only beside the C compiler and
/// otherwise falls back to the host `ar`. Apple's `ar` cannot index wasm
/// objects and writes an archive with no members, so the link misses every
/// symbol of a C dependency such as zstd. The pinned toolchain ships
/// `llvm-ar` with its llvm-tools component. `TARGET_AR` ranks below
/// `AR_wasm32_unknown_unknown` in cc-rs, so an archiver that the caller or the
/// project configures still wins.
fn configure_web_runtime_build_env(command: &mut std::process::Command) {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let llvm_ar = toolchain_llvm_ar(&rustc, command.get_current_dir());
    apply_web_archiver_default(command, std::env::var_os("TARGET_AR"), llvm_ar);
}

fn apply_web_archiver_default(
    command: &mut std::process::Command,
    inherited_target_ar: Option<std::ffi::OsString>,
    llvm_ar: Option<PathBuf>,
) {
    if let (None, Some(llvm_ar)) = (inherited_target_ar, llvm_ar) {
        command.env("TARGET_AR", llvm_ar);
    }
}

/// The `llvm-ar` of the toolchain that `rustc` belongs to, if it has one.
fn toolchain_llvm_ar(rustc: &std::ffi::OsStr, current_dir: Option<&Path>) -> Option<PathBuf> {
    let mut probe = std::process::Command::new(rustc);
    probe.args(["--print", "target-libdir"]);
    if let Some(dir) = current_dir {
        probe.current_dir(dir);
    }
    let output = probe.output().ok()?;
    if !output.status.success() {
        return None;
    }
    llvm_ar_beside_target_libdir(String::from_utf8(output.stdout).ok()?.trim())
}

/// `<sysroot>/lib/rustlib/<host>/lib` holds the host's libraries; llvm-tools
/// installs `llvm-ar` in the sibling `bin`.
fn llvm_ar_beside_target_libdir(target_libdir: &str) -> Option<PathBuf> {
    let llvm_ar = Path::new(target_libdir)
        .parent()?
        .join("bin")
        .join(format!("llvm-ar{}", std::env::consts::EXE_SUFFIX));
    llvm_ar.is_file().then_some(llvm_ar)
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

/// Search `dirs` in order, trying both GNU prefixes inside each directory
/// before moving on, so a directory holding either spelling wins over a later
/// one.
fn find_linux_cross_tool(tool: &str, dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let names = linux_cross_tool_names(tool);
    dirs.into_iter().find_map(|dir| {
        names
            .iter()
            .find_map(|name| acacia_fs::find_executable_in(name, [dir.as_path()]))
    })
}

fn linux_cross_tool_names(tool: &str) -> [String; 2] {
    [
        format!("x86_64-linux-gnu-{tool}"),
        format!("x86_64-unknown-linux-gnu-{tool}"),
    ]
}

/// Resolve the Android NDK root and LLVM toolchain executables Acacia uses
/// for Android runtime and native builds.
pub(super) fn resolve_android_native_toolchain()
-> Result<acacia_project::native_build::AndroidNativeToolchain, CliError> {
    let ndk = resolve_android_ndk().ok_or_else(|| {
        CliError::Other(
            "Android build requires the Android NDK. Set ANDROID_NDK_HOME, or install an NDK into the Android SDK (ANDROID_HOME, the default SDK directory, or the SDK whose adb is on PATH).".to_string(),
        )
    })?;
    resolve_android_native_toolchain_from_ndk(ndk)
}

pub(super) fn resolve_android_native_toolchain_from_ndk(
    ndk: PathBuf,
) -> Result<acacia_project::native_build::AndroidNativeToolchain, CliError> {
    let bin_dir = android_prebuilt_bin_dir(&ndk).ok_or_else(|| {
        CliError::Other(format!(
            "Android NDK at {} does not contain an LLVM prebuilt toolchain",
            ndk.display()
        ))
    })?;
    let clang = bin_dir.join(format!("aarch64-linux-android{ANDROID_MIN_OS_VERSION}-clang"));
    let clangxx = bin_dir.join(format!("aarch64-linux-android{ANDROID_MIN_OS_VERSION}-clang++"));
    let ar = bin_dir.join("llvm-ar");
    for tool in [&clang, &clangxx, &ar] {
        if !tool.exists() {
            return Err(CliError::Other(format!("Android NDK is missing {}", tool.display())));
        }
    }
    Ok(acacia_project::native_build::AndroidNativeToolchain {
        ndk_root: ndk,
        cc: clang,
        cxx: clangxx,
        ar,
    })
}

/// Wire the Android NDK cross toolchain into the runtime `cargo build`.
fn configure_android_runtime_build_env(command: &mut std::process::Command) -> Result<(), CliError> {
    let toolchain = resolve_android_native_toolchain()?;

    command.env("ANDROID_NDK_HOME", &toolchain.ndk_root);
    command.env("CC_aarch64_linux_android", &toolchain.cc);
    // C++ deps (oboe audio backend, meshopt) compile through the `cc` crate,
    // which needs the C++ driver explicitly. Without `CXX_*` cc-rs falls back to
    // the GNU-style name `aarch64-linux-android-clang++`, which the NDK does not
    // ship (its drivers carry the API-level suffix, e.g. `...android26-clang++`),
    // so the C++ sources fail to compile.
    command.env("CXX_aarch64_linux_android", &toolchain.cxx);
    command.env("AR_aarch64_linux_android", &toolchain.ar);
    command.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &toolchain.cc);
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
fn configure_windows_runtime_build_env(command: &mut std::process::Command) -> Result<(), CliError> {
    let gcc = resolve_mingw_tool("x86_64-w64-mingw32-gcc")?;
    let gxx = resolve_mingw_tool("x86_64-w64-mingw32-g++")?;
    let ar = resolve_mingw_tool("x86_64-w64-mingw32-ar")?;
    command.env("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", &gcc);
    command.env("CC_x86_64_pc_windows_gnu", &gcc);
    command.env("CXX_x86_64_pc_windows_gnu", &gxx);
    command.env("AR_x86_64_pc_windows_gnu", &ar);
    Ok(())
}

/// Extra `PATH` entries the NativeAOT `dotnet publish` needs for `target`.
///
/// On Android this is the NDK's LLVM `bin` directory: ILC shells out to
/// `clang` as the linker, and it must be the bionic cross-compiler rather than
/// any host clang earlier on `PATH`. Empty for every other target.
pub(super) fn nativeaot_toolchain_path_prepends(target: TargetPlatform) -> Result<Vec<PathBuf>, CliError> {
    if target != TargetPlatform::Android {
        return Ok(Vec::new());
    }

    let ndk = resolve_android_ndk().ok_or_else(|| {
        CliError::Other(
            "Android build requires the Android NDK. Set ANDROID_NDK_HOME, or install an NDK into the Android SDK (ANDROID_HOME, the default SDK directory, or the SDK whose adb is on PATH).".to_string(),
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

    let ndk_dir = crate::bundle::resolve_android_sdk()?.join("ndk");
    std::fs::read_dir(&ndk_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .max_by(|a, b| ndk_version_key(a).cmp(&ndk_version_key(b)))
}

/// Sort key for an NDK version directory name like `26.1.10909125`: the dotted
/// numeric components. A plain lexicographic sort orders `9.x` after `26.x`
/// (because '9' > '2'); comparing the parsed numbers picks the genuinely-highest
/// version. Non-numeric or missing components compare as 0.
fn ndk_version_key(path: &Path) -> Vec<u64> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.split('.').map(|part| part.parse::<u64>().unwrap_or(0)).collect())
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
#[path = "../tests/build/runtime_toolchain/mod.rs"]
mod tests;
