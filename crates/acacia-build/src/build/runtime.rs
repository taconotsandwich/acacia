use std::{collections::HashSet, path::PathBuf};

use acacia_engine_packages::{runtime_cargo_features_for_package, ResolvedEnginePackages};

use crate::platform::TargetPlatform;

use super::{
    cargo_jobs::append_explicit_jobs, runtime_toolchain::configure_runtime_build_env,
    workspace_root, BuildContext, CliError,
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
    append_explicit_jobs(&mut command);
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
    "acacia-window",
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

fn runtime_feature_is_enabled_for_build(feature: &str, headless: bool) -> bool {
    !headless || !HEADLESS_RUNTIME_FEATURE_EXCLUSIONS.contains(&feature)
}

pub(super) fn runtime_engine_package_ids_for_build(
    packages: &ResolvedEnginePackages,
    headless: bool,
) -> Vec<&str> {
    packages
        .enabled()
        .iter()
        .map(String::as_str)
        .filter(|package| {
            let features = runtime_cargo_features_for_package(package);
            features.is_empty()
                || features
                    .iter()
                    .any(|feature| runtime_feature_is_enabled_for_build(feature, headless))
        })
        .collect()
}

pub(super) fn runtime_cargo_features_for_build(
    packages: &ResolvedEnginePackages,
    headless: bool,
    target: TargetPlatform,
) -> Vec<String> {
    let mut features = Vec::new();
    let mut seen_features = HashSet::new();
    for package in runtime_engine_package_ids_for_build(packages, headless) {
        for feature in runtime_cargo_features_for_package(package) {
            if !runtime_feature_is_enabled_for_build(feature, headless) {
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
