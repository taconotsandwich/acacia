use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{runtime_cargo_features_for_package, ResolvedEnginePackages};

use crate::platform::TargetPlatform;

use super::{
    fs::{copy_dir_recursive, walk_files},
    wasm, workspace_root, BuildContext, CliError,
};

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

// Stages (copies) the runtime binary, scripts, and data into
// build/<target>/<profile>/linked/. Despite the name this performs no linking:
// the runtime was already linked by the cargo build in step_compile_runtime.
pub(super) fn step_link(
    ctx: &BuildContext,
    runtime_dir: &Path,
    scripts_dir: &Path,
) -> Result<PathBuf, CliError> {
    eprintln!(
        "step 13/14: staging runtime + scripts for {}...",
        ctx.target.as_str()
    );

    let output_dir = ctx.build_dir.join("linked");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let app_name = &ctx.manifest.project.name;
    copy_payload_dir(&ctx.build_dir.join("data"), &output_dir.join("data"))?;
    copy_payload_dir(scripts_dir, &output_dir.join("scripts"))?;
    prune_non_runtime_script_artifacts(&output_dir.join("scripts"))?;

    // Stage field_map.bin next to the executable as well as under scripts/.
    // Under NativeAOT single-file, ScriptRuntime's Assembly.Location is empty,
    // so the loader relies on AppContext.BaseDirectory (the executable dir).
    // Belt-and-braces with the loader's `scripts/field_map.bin` candidate.
    let staged_field_map = output_dir.join("scripts").join("field_map.bin");
    if staged_field_map.exists() {
        std::fs::copy(&staged_field_map, output_dir.join("field_map.bin"))?;
    }

    match ctx.target {
        TargetPlatform::Windows => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let exe_path = output_dir.join(format!("{app_name}.exe"));
            std::fs::copy(runtime, &exe_path)?;
            eprintln!("  staged executable: {}", exe_path.display());
        }
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let exe_path = output_dir.join(app_name);
            std::fs::copy(runtime, &exe_path)?;
            make_executable(&exe_path)?;
            eprintln!("  staged executable: {}", exe_path.display());
        }
        TargetPlatform::Android => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let lib_path = output_dir.join("libacacia_runtime.so");
            std::fs::copy(runtime, &lib_path)?;
            eprintln!("  staged Android native library: {}", lib_path.display());
        }
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let lib_path = output_dir.join("libacacia_runtime.a");
            std::fs::copy(runtime, &lib_path)?;
            eprintln!("  staged iOS static library: {}", lib_path.display());
        }
        TargetPlatform::Web => {
            let runtime = find_runtime_wasm_artifact(runtime_dir)?;
            let pkg_dir = output_dir.join("pkg");
            std::fs::create_dir_all(&pkg_dir)?;
            wasm::run_wasm_bindgen(ctx, &runtime, &pkg_dir)?;
            eprintln!(
                "  generated web wasm-bindgen package: {}",
                pkg_dir.display()
            );
        }
    }
    Ok(output_dir)
}

fn find_runtime_wasm_artifact(runtime_dir: &Path) -> Result<PathBuf, CliError> {
    let binary_name = "acacia_runtime.wasm";
    let direct = runtime_dir.join(binary_name);
    if direct.is_file() {
        return Ok(direct);
    }

    let files = walk_files(runtime_dir)?;
    let mut candidates: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name == binary_name)
                .unwrap_or(false)
        })
        .collect();
    candidates.sort_by_key(|path| {
        let depth = path.components().count();
        (depth, path.clone())
    });
    candidates.into_iter().next().ok_or_else(|| {
        CliError::Other(format!(
            "wasm runtime artifact not found in {}",
            runtime_dir.display()
        ))
    })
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

fn find_runtime_artifact(target: TargetPlatform, runtime_dir: &Path) -> Result<PathBuf, CliError> {
    let binary_name = match target {
        TargetPlatform::Windows => "acacia-runtime.exe",
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS => "acacia-runtime",
        TargetPlatform::Android => "libacacia_runtime.so",
        TargetPlatform::Ios | TargetPlatform::IosSimulator => "libacacia_runtime.a",
        TargetPlatform::Web => "acacia_runtime.wasm",
    };

    // Fast path: cargo places the top-level binary directly in the artifact
    // directory. Checking it avoids walking the whole target tree, which for a
    // host build is now the shared workspace `target/` (tens of thousands of
    // files under deps/ and incremental/).
    let direct = runtime_dir.join(binary_name);
    if direct.is_file() {
        return Ok(direct);
    }

    let files = walk_files(runtime_dir)?;
    let mut candidates: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name == binary_name)
                .unwrap_or(false)
        })
        .collect();
    // Prefer top-level cargo target outputs over `deps/<hash>` copies.
    candidates.sort_by_key(|p| {
        let depth = p.components().count();
        (depth, p.clone())
    });
    candidates.into_iter().next().ok_or_else(|| {
        CliError::Other(format!(
            "runtime artifact for {} not found in {}",
            target.as_str(),
            runtime_dir.display()
        ))
    })
}

pub(super) fn copy_payload_dir(src: &Path, dst: &Path) -> Result<(), CliError> {
    if !src.exists() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    Ok(())
}

/// Remove script-staging artefacts that the CoreCLR runtime should not see:
///   * Source-generator analyzer assemblies (`Acacia.SourceGenerator.*`) — these
///     are netstandard2.0 build-time analyzers, never used at runtime.
///   * Any `*.runtimeconfig.json` whose stem is not the entry assembly. The
///     runtime's loader picks the first `*.runtimeconfig.json` alphabetically;
///     if the engine's runtimeconfig is left in place, GameAssembly never loads.
///     Acacia.Engine.dll itself is fine to leave behind — it's pulled in via
///     GameAssembly.deps.json.
pub(super) fn prune_non_runtime_script_artifacts(scripts_dir: &Path) -> Result<(), CliError> {
    if !scripts_dir.exists() {
        return Ok(());
    }
    let mut entry_stem: Option<String> = None;
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        // Identify the project's entry assembly by looking for the runtimeconfig
        // that is *not* one of the engine's own stems.
        if name.ends_with(".runtimeconfig.json")
            && !name.starts_with("Acacia.Engine.")
            && !name.starts_with("Acacia.SourceGenerator.")
        {
            let stem = name.trim_end_matches(".runtimeconfig.json").to_string();
            entry_stem = Some(stem);
            break;
        }
    }
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };

        // Match the analyzer assembly stem with a trailing dot so we only
        // drop `Acacia.SourceGenerator.dll`/`.pdb`/`.runtimeconfig.json`/
        // `.runtimeconfig.dev.json`/`.deps.json` and never an unrelated
        // assembly that happens to share the prefix.
        let drop = if name.starts_with("Acacia.SourceGenerator.") {
            true
        } else if name.ends_with(".runtimeconfig.json") || name.ends_with(".runtimeconfig.dev.json")
        {
            if let Some(stem) = entry_stem.as_deref() {
                !name.starts_with(stem)
            } else {
                // No entry runtimeconfig found — keep everything (don't break the build).
                false
            }
        } else {
            false
        };

        if drop {
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

fn make_executable(path: &Path) -> Result<(), CliError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
