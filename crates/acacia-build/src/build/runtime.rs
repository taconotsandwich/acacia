use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{runtime_cargo_features_for_package, ResolvedEnginePackages};

use crate::platform::TargetPlatform;

use super::{workspace_root, BuildContext, CliError};

pub(super) fn step_compile_runtime(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    let target_triple = ctx.target.rust_target();
    eprintln!(
        "step 12/14: compiling Rust runtime for {}{}...",
        target_triple,
        if ctx.headless { " (headless)" } else { "" }
    );

    let is_host = ctx.target == TargetPlatform::detect_host();
    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };

    // For a host-platform build, reuse the engine workspace's own target
    // directory and omit `--target`: the ~400-crate runtime dependency closure
    // is then shared with ordinary `cargo build` artifacts instead of being
    // cold-compiled into a private per-project directory (and forked from the
    // host-default layout by an explicit `--target <host triple>`). Cross
    // compiles keep an explicit `--target` and an isolated per-project target
    // dir.
    let (target_dir, artifact_dir) = if is_host {
        let ws_target = workspace_root().join("target");
        let artifact = ws_target.join(profile_dir);
        (ws_target, artifact)
    } else {
        let out = ctx.build_dir.join("runtime");
        let artifact = out.join(target_triple).join(profile_dir);
        (out, artifact)
    };
    std::fs::create_dir_all(&target_dir)?;

    let mut command = std::process::Command::new("cargo");
    command
        .arg(runtime_cargo_subcommand(ctx.target))
        .arg("--manifest-path")
        .arg(workspace_root().join("Cargo.toml"))
        .arg("-p")
        .arg("acacia-runtime")
        .args(runtime_cargo_target_args(ctx.target));
    if !is_host {
        command.arg("--target").arg(target_triple);
    }
    command
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(&target_dir);
    let features = runtime_cargo_features_for_build(&ctx.engine_packages, ctx.headless, ctx.target);
    if !features.is_empty() {
        command.arg("--features").arg(features.join(","));
    }
    // RELEASE static linking (the design notes): hand the native-plugin staticlib
    // archives to `acacia-runtime/build.rs`, which force-loads each whole
    // archive into the host bin so the plugin's symbols land in the executable.
    // The list is empty for dev builds (plugins load dynamically there).
    if !ctx.native_plugin_staticlibs.is_empty() {
        let joined = std::env::join_paths(&ctx.native_plugin_staticlibs)
            .map_err(|e| CliError::Other(format!("failed to join plugin staticlib paths: {e}")))?;
        command.env(
            "ACACIA_PLUGIN_STATICLIBS",
            joined.to_string_lossy().to_string(),
        );
    }
    configure_runtime_build_env(ctx.target, &mut command)?;

    let output = command
        .output()
        .map_err(|e| CliError::Other(format!("failed to run cargo build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "cargo build failed: {}",
            stderr.trim()
        )));
    }

    eprintln!("  runtime compiled to {}", artifact_dir.display());
    Ok(artifact_dir)
}

const HEADLESS_RUNTIME_FEATURE_EXCLUSIONS: &[&str] = &[
    "acacia-input",
    "acacia-render",
    "acacia-render2d",
    "acacia-render3d",
    "acacia-ui",
    "acacia-audio",
    "acacia-video",
    "acacia-terrain",
    "acacia-cloth",
    "acacia-particles2d",
    "acacia-particles3d",
];

pub(super) fn runtime_cargo_features_for_build(
    packages: &ResolvedEnginePackages,
    headless: bool,
    target: TargetPlatform,
) -> Vec<String> {
    let mut features = Vec::new();
    let mut seen_features = HashSet::new();
    for package in packages.enabled() {
        for feature in runtime_cargo_features_for_package(package) {
            if headless && HEADLESS_RUNTIME_FEATURE_EXCLUSIONS.contains(feature) {
                continue;
            }
            if seen_features.insert(*feature) {
                features.push((*feature).to_string());
            }
        }
    }
    if headless {
        features.push("server".to_string());
    }
    if target == TargetPlatform::Web {
        features.push("web".to_string());
    }
    features
}

// iOS builds the runtime through `cargo rustc` (not `cargo build`) so that
// `runtime_cargo_target_args` can pass `--crate-type staticlib`, restricting the
// build to the single archive the generated Xcode project consumes. Every other
// target uses `cargo build`.
pub(super) fn runtime_cargo_subcommand(target: TargetPlatform) -> &'static str {
    match target {
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "rustc",
        _ => "build",
    }
}

pub(super) fn runtime_cargo_target_args(target: TargetPlatform) -> Vec<&'static str> {
    match target {
        // iOS links the runtime statically into the app binary (the Xcode
        // project force-loads `libacacia_runtime.a`), so only the staticlib is
        // needed. `acacia-runtime`'s manifest also declares a `cdylib`, but its
        // `-dynamiclib` link fails on iOS: `NativeAotRuntime::from_static` binds
        // the managed NativeAOT entry points as `extern "C"` symbols that are
        // resolved only at the final app link (against `GameAssembly.a`), never
        // during this Rust build. `cargo rustc --crate-type staticlib` overrides
        // the manifest crate-type list and skips that unused, failing cdylib.
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            vec!["--lib", "--crate-type", "staticlib"]
        }
        // Android needs the cdylib (`libacacia_runtime.so`) for JNI loading.
        TargetPlatform::Android => vec!["--lib"],
        TargetPlatform::Web => vec!["--lib"],
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => {
            vec!["--bin", "acacia-runtime"]
        }
    }
}

pub(super) fn configure_runtime_build_env(
    target: TargetPlatform,
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    match target {
        TargetPlatform::Android => configure_android_runtime_build_env(command),
        TargetPlatform::Windows => configure_windows_runtime_build_env(command),
        _ => Ok(()),
    }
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
        .map(|dir| dir.join(name))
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
