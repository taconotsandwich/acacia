use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

use acacia_project::manifest::BuildReleaseSection;

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    release_profile::panic_strategy_cargo_env, runtime_toolchain::configure_runtime_build_env,
    BuildContext, CliError,
};

pub(super) fn step_build_native_plugins(ctx: &mut BuildContext) -> Result<(), CliError> {
    eprintln!("step 9/14: building native plugins...");
    if ctx.manifest.native_plugins.is_empty() {
        eprintln!("  no native plugins declared, skipping");
        return Ok(());
    }
    if ctx.target == TargetPlatform::Web {
        return Err(CliError::Other(
            "web target does not support native plugin libraries".to_string(),
        ));
    }

    let profile_subdir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };

    // RELEASE static linking (the design notes "Release Builds: Static Linking"):
    // in release builds each plugin is compiled as a `staticlib` and force-linked
    // into the host executable by `step_compile_runtime` + the runtime build
    // script, rather than shipped as a dylib and loaded at boot. DEV builds keep
    // the cdylib + copy-to-`data/plugins/` + dynamic-load path unchanged.
    let release = ctx.profile == BuildProfile::Release;
    let target_triple = ctx.target.rust_target();

    // Static linking force-retains a single shared `_acacia_manifest` anchor, so
    // it can only pull ONE plugin's objects into the host binary (the C-ABI flat
    // namespace also means cross-plugin symbol collisions). With more than one
    // plugin, fall back to dynamic dylib loading, which has no such constraint
    // (each plugin is an independent library).
    let use_static = release && ctx.manifest.native_plugins.len() == 1;
    if release && !use_static {
        eprintln!(
            "  note: static linking supports a single native plugin; {} declared, loading dynamically",
            ctx.manifest.native_plugins.len()
        );
    }

    let plugins_out = ctx.build_dir.join("data").join("plugins");
    if !use_static {
        std::fs::create_dir_all(&plugins_out)?;
    }

    let mut outputs = std::collections::HashMap::new();
    let mut staticlibs = Vec::new();
    let mut statics = Vec::new();
    let mut inline_plugin = None;
    for (key, dep) in &ctx.manifest.native_plugins {
        let crate_dir = ctx.project_dir.join(&dep.path);

        let cargo_toml = std::fs::read_to_string(crate_dir.join("Cargo.toml"))?;
        let parsed: toml::Value = toml::from_str(&cargo_toml)
            .map_err(|e| CliError::Other(format!("native plugin '{key}': {e}")))?;
        let pkg_name = parsed
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(|name| name.as_str())
            .ok_or_else(|| {
                CliError::Other(format!(
                    "native plugin '{key}': {} missing [package].name",
                    crate_dir.display()
                ))
            })?;

        // Inline route (host client release, single Rust-script plugin):
        // skip the standalone staticlib and let `step_compile_runtime` compile
        // the plugin inside the generated host crate's cargo graph, where fat
        // LTO strips the duplicated engine closure the force-loaded archive would
        // otherwise carry. Still record the plugin as static so the runtime
        // manifest lists it and the boot probe reaches its `_acacia_scripts_v1`
        // in the host image; leave `staticlibs` empty so nothing is force-loaded.
        let inline = use_static
            && !ctx.is_server()
            && super::runtime::runtime_uses_host_target(ctx.target, false)
            && super::inline_host::plugin_declares_rust_scripts(&parsed);
        if inline {
            let plugin_crate_dir =
                std::fs::canonicalize(&crate_dir).unwrap_or_else(|_| crate_dir.clone());
            inline_plugin = Some(super::inline_host::InlineStaticPlugin {
                key: key.clone(),
                pkg_name: pkg_name.to_string(),
                crate_dir: plugin_crate_dir,
            });
            statics.push(key.clone());
            eprintln!(
                "  inlining native plugin '{key}' into the host cargo graph (release static, single Rust-script plugin)"
            );
            continue;
        }

        let artifact_lock =
            acquire_native_plugin_build_lock(&crate_dir, ctx.target, profile_subdir)?;
        let mut command = std::process::Command::new("cargo");
        if use_static {
            // `cargo rustc --crate-type staticlib` overrides the crate's
            // declared `[lib] crate-type` for this build. Pass `--target` so
            // the archive matches the runtime's target (cargo then nests the
            // output under the triple, i.e. `target/<triple>/release/`).
            //
            // `-C codegen-units=1` co-locates ALL of the plugin's `#[no_mangle]`
            // exports in a single object alongside `_acacia_manifest`. The
            // runtime build script force-retains that one entry symbol (`-u`),
            // which then pulls in every export; with >1 codegen unit rustc could
            // scatter exports across objects and `-u` would miss the ones not
            // referenced from the manifest's object. See
            // `acacia-runtime/build.rs` `link_static_native_plugins`.
            command
                .arg("rustc")
                .arg("--release")
                .arg("--target")
                .arg(target_triple)
                .arg("--crate-type")
                .arg("staticlib");
            super::cargo_jobs::append_explicit_jobs(&mut command);
            configure_native_plugin_server_build(&mut command, &parsed, ctx.is_server());
            command
                .arg("--")
                .arg("-Ccodegen-units=1")
                .current_dir(&crate_dir);
        } else {
            command
                .arg("build")
                .arg("--target")
                .arg(target_triple)
                .current_dir(&crate_dir);
            if release {
                command.arg("--release");
            }
            super::cargo_jobs::append_explicit_jobs(&mut command);
            configure_native_plugin_server_build(&mut command, &parsed, ctx.is_server());
        }
        configure_runtime_build_env(ctx.target, &mut command)?;
        configure_native_plugin_panic_strategy(&mut command, release, &ctx.manifest.build.release);
        let output = command.output().map_err(|e| {
            CliError::Other(format!("native plugin '{key}': failed to run cargo: {e}"))
        })?;
        if !output.status.success() {
            return Err(CliError::Other(format!(
                "native plugin '{key}' failed to build:\n{}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }

        if use_static {
            let filename = staticlib_filename_for_target(pkg_name, ctx.target);
            let archive = native_plugin_staticlib_output_path(&crate_dir, pkg_name, ctx.target);
            if !archive.exists() {
                return Err(CliError::Other(format!(
                    "native plugin '{key}': expected staticlib at {} after build",
                    archive.display()
                )));
            }
            let snapshot = snapshot_native_plugin_artifact(
                &archive,
                &ctx.build_dir
                    .join("native-plugins")
                    .join(key)
                    .join(&filename),
            )?;
            let abs = std::fs::canonicalize(&snapshot).unwrap_or(snapshot);
            staticlibs.push(abs);
            statics.push(key.clone());
            eprintln!("  built native plugin '{key}' as staticlib ({filename})");
        } else {
            let src =
                native_plugin_dylib_output_path(&crate_dir, pkg_name, ctx.target, profile_subdir);
            let filename = dylib_filename_for_target(pkg_name, ctx.target);
            snapshot_native_plugin_artifact(&src, &plugins_out.join(&filename))
                .map_err(|error| CliError::Other(format!("native plugin '{key}': {error}")))?;
            outputs.insert(key.clone(), format!("plugins/{filename}"));
            eprintln!("  built native plugin '{key}' -> plugins/{filename}");
        }
        drop(artifact_lock);
    }

    ctx.native_plugin_outputs = outputs;
    ctx.native_plugin_staticlibs = staticlibs;
    ctx.native_plugin_statics = statics;
    ctx.inline_static_plugin = inline_plugin;
    Ok(())
}

pub(super) fn acquire_native_plugin_build_lock(
    crate_dir: &Path,
    target: TargetPlatform,
    profile: &str,
) -> Result<File, CliError> {
    let target_dir = crate_dir.join("target");
    std::fs::create_dir_all(&target_dir)?;
    let lock_path = target_dir.join(format!(
        ".acacia-native-plugin-{}-{profile}.lock",
        target.rust_target()
    ));
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    lock_file.lock().map_err(|error| {
        CliError::Other(format!(
            "failed to lock native plugin build at {}: {error}",
            lock_path.display()
        ))
    })?;
    Ok(lock_file)
}

pub(super) fn snapshot_native_plugin_artifact(
    source: &Path,
    destination: &Path,
) -> Result<PathBuf, CliError> {
    if !source.is_file() {
        return Err(CliError::Other(format!(
            "native plugin artifact not found at {}",
            source.display()
        )));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(source, destination).map_err(|error| {
        CliError::Other(format!(
            "failed to snapshot native plugin artifact {} -> {}: {error}",
            source.display(),
            destination.display()
        ))
    })?;
    Ok(destination.to_path_buf())
}

/// Inject the project's release panic strategy into a native plugin's cargo
/// graph so the plugin can never carry a different strategy than the host
/// image it is force-linked into (staticlib route) or loaded by (dylib
/// route) — mixing abort and unwind code in one process is undefined
/// behavior. The strategy comes from `release_profile`'s single shared
/// source; the plugin's other profile knobs stay its own (only the panic
/// strategy is ABI-relevant across the boundary). Dev builds are untouched:
/// `[build.release]` governs the release profile only, so the dev/hot-reload
/// dylib path keeps unwinding regardless of the knob.
pub(super) fn configure_native_plugin_panic_strategy(
    command: &mut std::process::Command,
    release: bool,
    release_section: &BuildReleaseSection,
) {
    if !release {
        return;
    }
    if let Some((key, value)) = panic_strategy_cargo_env(release_section) {
        command.env(key, value);
    }
}

pub(super) fn configure_native_plugin_server_build(
    command: &mut std::process::Command,
    manifest: &toml::Value,
    server: bool,
) {
    if !server {
        return;
    }

    // Build scripts can use this unconditionally. A plugin that declares the
    // standard `server` feature opts into a dependency-stripped build: its
    // defaults are disabled and the server feature must include every shared
    // capability it needs. Role-neutral plugins need not declare the feature.
    command.env("ACACIA_SERVER", "1");
    let has_server_feature = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some_and(|features| features.contains_key("server"));
    if has_server_feature {
        command
            .arg("--no-default-features")
            .arg("--features")
            .arg("server");
    }
}

pub(super) fn native_plugin_dylib_output_path(
    crate_dir: &Path,
    crate_name: &str,
    target: TargetPlatform,
    profile: &str,
) -> PathBuf {
    crate_dir
        .join("target")
        .join(target.rust_target())
        .join(profile)
        .join(dylib_filename_for_target(crate_name, target))
}

pub(super) fn native_plugin_staticlib_output_path(
    crate_dir: &Path,
    crate_name: &str,
    target: TargetPlatform,
) -> PathBuf {
    crate_dir
        .join("target")
        .join(target.rust_target())
        .join("release")
        .join(staticlib_filename_for_target(crate_name, target))
}

/// Platform-specific filename of a Rust `cdylib` for `crate_name`.
/// `-` is replaced by `_`, matching cargo's crate artifact naming.
pub(super) fn dylib_filename_for_target(crate_name: &str, target: TargetPlatform) -> String {
    let lib_name = crate_name.replace('-', "_");
    match target {
        TargetPlatform::Windows => format!("{lib_name}.dll"),
        TargetPlatform::MacOS | TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            format!("lib{lib_name}.dylib")
        }
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::Android => format!("lib{lib_name}.so"),
        TargetPlatform::Web => unreachable!("web target does not build native plugin dylibs"),
    }
}

/// Platform-specific filename of a Rust `staticlib` archive for `crate_name`.
/// `cargo rustc --crate-type staticlib` writes `lib<name>.a` on Unix-like and
/// Windows-GNU targets.
pub(super) fn staticlib_filename_for_target(crate_name: &str, target: TargetPlatform) -> String {
    let lib_name = crate_name.replace('-', "_");
    match target {
        TargetPlatform::Windows
        | TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::MacOS
        | TargetPlatform::Android
        | TargetPlatform::Ios
        | TargetPlatform::IosSimulator => format!("lib{lib_name}.a"),
        TargetPlatform::Web => unreachable!("web target does not build native plugin staticlibs"),
    }
}
