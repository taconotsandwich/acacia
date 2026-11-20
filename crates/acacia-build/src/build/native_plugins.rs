use std::{
    fs::OpenOptions,
    path::{Path, PathBuf},
};

use acacia_file_lock::FileLock;
use acacia_project::native_plugins::{
    PrebuiltNativePlugin, prebuilt_native_plugins, resolve_native_plugins_for_target,
};
use acacia_scripting_core::ScriptReferenceFieldRegistry;
use camino::{Utf8Path, Utf8PathBuf};

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    BuildContext, CliError, project_play::inspect_project_scripts,
    runtime_toolchain::configure_runtime_build_env, workspace_root,
};

pub(super) fn step_build_native_plugins(ctx: &mut BuildContext) -> Result<(), CliError> {
    ctx.script_reference_fields = ScriptReferenceFieldRegistry::new();
    ctx.native_plugin_outputs.clear();
    ctx.native_plugin_script_manifests.clear();
    ctx.embedded_native_plugins.clear();
    ctx.host_plugins.clear();
    let rust_scripting_product = ctx
        .engine_packages
        .enabled()
        .iter()
        .any(|package| package == "acacia-script-rs");
    if rust_scripting_product && ctx.target == TargetPlatform::Web {
        validate_rust_script_product(true, ctx.target, ctx.is_server(), 0)?;
    }
    if ctx.manifest.native_plugins.is_empty() {
        validate_rust_script_product(rust_scripting_product, ctx.target, ctx.is_server(), 0)?;
        eprintln!("  no native plugins declared, skipping");
        return Ok(());
    }
    if ctx.target == TargetPlatform::Web {
        return Err(CliError::Other(
            "web target does not support native plugin libraries".to_string(),
        ));
    }

    let release = ctx.profile == BuildProfile::Release;
    let embedded = release
        || ctx.host_kind().is_no_std()
        || rust_scripting_product
        || ctx.test_host == Some(super::context::TestBuildHost::Player);
    let profile_subdir = if release { "release" } else { "debug" };
    let target_triple = ctx.rust_target().to_string();
    let prebuilt = prebuilt_plugins(ctx, &target_triple)?;
    let crates = ctx
        .manifest
        .native_plugins
        .values()
        .any(|plugin| plugin.crate_path().is_some());

    if release
        && crates
        && ctx.test_host != Some(super::context::TestBuildHost::Player)
        && !ctx.host_kind().is_no_std()
        && !release_host_builds_for(ctx.target, ctx.is_server())
    {
        return Err(CliError::Other(format!(
            "release native plugins require the native desktop host target; '{}' cannot use the embedded host cargo graph",
            ctx.target.package_token()
        )));
    }

    let plugins_out = ctx.build_dir.join("data").join("plugins");
    if !release {
        std::fs::create_dir_all(&plugins_out)?;
    }

    let mut outputs = std::collections::HashMap::new();
    let mut script_manifests = std::collections::HashMap::new();
    let mut embedded_names = Vec::new();
    let mut host_plugins = Vec::new();
    let plugins = resolve_native_plugins_for_target(
        &ctx.project_dir,
        &ctx.manifest,
        &target_triple,
        ctx.is_server(),
        ctx.process_deadline,
        &|| {
            ctx.process_cancellation
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        },
    )
    .map_err(CliError::from)?;
    let plugins = plugins
        .into_iter()
        .map(|plugin| {
            let scripts = plugin.needs_script_host(ctx.test_host.is_some());
            (plugin, scripts)
        })
        .collect::<Vec<_>>();
    let script_host_count = plugins
        .iter()
        .filter(|(plugin, selected)| {
            // Test-only dependencies need no shipping scripting package. If
            // enabled, that package can be satisfied by the explicit test graph.
            if rust_scripting_product {
                *selected
            } else {
                plugin.links_script_api
            }
        })
        .count();
    validate_rust_script_product(
        rust_scripting_product,
        ctx.target,
        ctx.is_server(),
        script_host_count,
    )?;

    let script_plugins = plugins
        .iter()
        .filter(|(_, scripts)| *scripts)
        .map(|(plugin, _)| plugin.clone())
        .collect::<Vec<_>>();
    if !script_plugins.is_empty() {
        let (host, host_triple) = inspection_host(ctx, &target_triple)?;
        let inspected = inspect_project_scripts(
            ctx,
            &ctx.project_dir,
            &script_plugins,
            host,
            &host_triple,
            release,
            ctx.is_server(),
        )?;
        merge_script_reference_fields(
            &mut ctx.script_reference_fields,
            "project scripts",
            &inspected.reference_fields,
        )?;
        if !embedded {
            let document = "rust-scripts.json";
            snapshot_native_plugin_artifact(&inspected.document, &plugins_out.join(document))?;
            script_manifests.insert("project-scripts".to_owned(), format!("plugins/{document}"));
        }
    }

    for (plugin, links_script_api) in plugins {
        let key = &plugin.key;
        let crate_dir = &plugin.crate_dir;
        let parsed = &plugin.cargo_manifest;
        let package_name = plugin.package_name.as_str();
        let library_name = plugin.library_name.as_str();

        if embedded {
            let plugin_crate_dir =
                std::fs::canonicalize(crate_dir).unwrap_or_else(|_| crate_dir.clone());
            let host_plugin = super::embedded_host::EmbeddedNativePlugin {
                key: key.clone(),
                package_name: package_name.to_string(),
                crate_dir: plugin_crate_dir,
                server_feature: super::embedded_host::plugin_declares_server_feature(parsed),
                tests_feature: plugin.declares_test_feature(),
                features: plugin.features.clone(),
            };
            embedded_names.push(key.clone());
            eprintln!("  selected native plugin '{key}' for the embedded host cargo graph");
            host_plugins.push(host_plugin);
            continue;
        }

        if links_script_api {
            continue;
        }

        if !plugin.declares_cdylib() {
            return Err(CliError::Other(format!(
                "native plugin '{key}': {} [lib].crate-type must include 'cdylib' for a dev/editor build",
                crate_dir.join("Cargo.toml").display()
            )));
        }

        let target_directory = super::cargo_graph::plugin_target_directory(
            ctx,
            &plugin,
            &target_triple,
            ctx.is_server(),
        )?;
        let artifact_lock = acquire_native_plugin_build_lock(
            target_directory.as_std_path(),
            &target_triple,
            profile_subdir,
            ctx.process_deadline,
            &|| {
                ctx.process_cancellation
                    .as_ref()
                    .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            },
        )?;
        let mut command = plugin_command(ctx, &workspace_root(), &plugin, &target_triple)?;
        let output = ctx.run_command(&mut command, &format!("build native plugin '{key}'"))?;
        if !output.status.success() {
            return Err(CliError::Other(format!(
                "native plugin '{key}' failed to build ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )));
        }

        let src = native_plugin_dylib_output_path(
            &target_directory,
            library_name,
            ctx.target,
            &target_triple,
            profile_subdir,
        )?;
        let filename = dylib_filename_for_target(library_name, ctx.target)?;
        let relative = stage_native_plugin_artifact(
            src.as_std_path(),
            &ctx.build_dir.join("data"),
            key,
            &filename,
        )
        .map_err(|error| CliError::Other(format!("native plugin '{key}': {error}")))?;
        eprintln!("  built native plugin '{key}' -> {relative}");
        outputs.insert(key.clone(), relative);
        drop(artifact_lock);
    }

    // A built library ships as it is in every profile: there is nothing to
    // compile into the player, so the runtime loads it like a dev plugin.
    for plugin in prebuilt {
        let key = &plugin.key;
        let filename = plugin
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let relative =
            stage_native_plugin_artifact(&plugin.path, &ctx.build_dir.join("data"), key, &filename)
                .map_err(|error| CliError::Other(format!("native plugin '{key}': {error}")))?;
        eprintln!("  staged native plugin library '{key}' -> {relative}");
        outputs.insert(key.clone(), relative);
    }

    ctx.native_plugin_outputs = outputs;
    ctx.native_plugin_script_manifests = script_manifests;
    ctx.embedded_native_plugins = embedded_names;
    ctx.host_plugins = host_plugins;
    Ok(())
}

/// The built libraries the manifest lists for `target_triple`. A player that
/// links its plugins in cannot load one, so such a target refuses them.
fn prebuilt_plugins(
    ctx: &BuildContext,
    target_triple: &str,
) -> Result<Vec<PrebuiltNativePlugin>, CliError> {
    let linked = ctx.host_kind().is_no_std()
        || matches!(
            ctx.target,
            TargetPlatform::Ios | TargetPlatform::IosSimulator | TargetPlatform::Bare
        );
    let library = ctx
        .manifest
        .native_plugins
        .iter()
        .filter(|(_, plugin)| plugin.crate_path().is_none())
        .map(|(key, _)| key)
        .min();
    if linked && let Some(key) = library {
        return Err(CliError::Other(format!(
            "native plugin '{key}' ships a built library, which {target_triple} cannot load: plugins for it are linked into the player"
        )));
    }
    prebuilt_native_plugins(&ctx.project_dir, &ctx.manifest, target_triple, |_| true)
        .map_err(CliError::from)
}

pub(super) fn validate_rust_script_product(
    enabled: bool,
    target: TargetPlatform,
    server: bool,
    script_host_count: usize,
) -> Result<(), CliError> {
    if enabled && target == TargetPlatform::Web {
        return Err(CliError::Other(
            "Rust scripting products are not supported on web because they require one native plugin host"
                .to_string(),
        ));
    }
    let graph = if server { "server" } else { "client" };
    if enabled && script_host_count == 0 {
        return Err(CliError::Other(format!(
            "Rust scripting requires at least one script-bearing native plugin, but the resolved {graph} graph contains {script_host_count}"
        )));
    }
    if !enabled && script_host_count != 0 {
        return Err(CliError::Other(format!(
            "the resolved {graph} graph contains {script_host_count} script-bearing native plugin(s), but the 'acacia-script-rs' engine package is not enabled"
        )));
    }
    Ok(())
}

/// The host the inspection image has to run on, and the triple it is built for.
///
/// A no-std host cannot run the image it would produce, so that case resolves
/// the native desktop host the way the metadata artifact build always has.
/// Every other build inspects on the target it is already producing, which for
/// this step is always a desktop host.
fn inspection_host(
    ctx: &BuildContext,
    target_triple: &str,
) -> Result<(TargetPlatform, String), CliError> {
    if inspection_runs_on_target(ctx.host_kind().is_no_std(), ctx.target) {
        return Ok((ctx.target, target_triple.to_string()));
    }
    let host =
        TargetPlatform::detect_native_host().ok_or(CliError::NoStdMetadataHostUnavailable)?;
    let triple = host
        .fixed_rust_target()
        .expect("native desktop hosts have fixed Rust targets")
        .to_string();
    Ok((host, triple))
}

/// Script metadata comes from running the inspection binary, so it is built for
/// the target only when that target's executables run on this machine. Every
/// cross target (mobile, web, a desktop cross build) inspects on the native host.
pub(super) fn inspection_runs_on_target(no_std_host: bool, target: TargetPlatform) -> bool {
    !no_std_host && target.is_native_host()
}

/// Fold one plugin's authored-reference metadata into the build's single table.
fn merge_script_reference_fields(
    destination: &mut ScriptReferenceFieldRegistry,
    plugin_name: &str,
    fields: &ScriptReferenceFieldRegistry,
) -> Result<(), CliError> {
    destination.merge(fields).map_err(|error| {
        CliError::Other(format!(
            "native Rust-script plugin '{plugin_name}' conflicts with another selected script host: {error}"
        ))
    })
}

pub(super) fn acquire_native_plugin_build_lock(
    target_dir: &Path,
    target_triple: &str,
    profile: &str,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<FileLock, CliError> {
    acacia_process_supervisor::check_cancellation("lock native plugin build", deadline, canceled)?;
    std::fs::create_dir_all(target_dir)?;
    let lock_path = target_dir.join(format!(
        ".acacia-native-plugin-{}-{profile}.lock",
        target_triple
    ));
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    acacia_process_supervisor::lock_file(lock_file, "lock native plugin build", deadline, canceled)
        .map_err(Into::into)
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

pub(super) fn stage_native_plugin_artifact(
    source: &Path,
    data_dir: &Path,
    key: &str,
    filename: &str,
) -> Result<String, CliError> {
    // Hex encodes the logical identity without collisions on case-insensitive
    // filesystems, while preserving the library's own filename.
    let identity: String = key.bytes().map(|byte| format!("{byte:02x}")).collect();
    let relative = format!("plugins/{identity}/{filename}");
    snapshot_native_plugin_artifact(source, &data_dir.join(&relative))?;
    Ok(relative)
}

pub(super) fn native_plugin_dylib_output_path(
    target_dir: &Utf8Path,
    crate_name: &str,
    target: TargetPlatform,
    target_triple: &str,
    profile: &str,
) -> Result<Utf8PathBuf, CliError> {
    Ok(target_dir
        .join(target_triple)
        .join(profile)
        .join(dylib_filename_for_target(crate_name, target)?))
}

/// Platform-specific filename of a Rust `cdylib` for `crate_name`.
/// `-` is replaced by `_`, matching cargo's crate artifact naming.
pub(super) fn dylib_filename_for_target(
    crate_name: &str,
    target: TargetPlatform,
) -> Result<String, CliError> {
    let lib_name = crate_name.replace('-', "_");
    Ok(match target {
        TargetPlatform::Windows => format!("{lib_name}.dll"),
        TargetPlatform::MacOS | TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            format!("lib{lib_name}.dylib")
        }
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu
        | TargetPlatform::Android => format!("lib{lib_name}.so"),
        TargetPlatform::Web => {
            return Err(CliError::Other(
                "web target does not build native plugin dylibs".to_string(),
            ));
        }
        TargetPlatform::Bare => return Err(CliError::BareHostPending),
    })
}

/// Append the real cause to a cargo failure raised for a plugin whose manifest
/// reaches the engine through a different acacia checkout than the one this CLI
/// was built from.
///
/// Cargo reports only the symptom - `package collision in the lockfile: packages
/// acacia-app v0.1.0 (A) and acacia-app v0.1.0 (B) are different` - because from
/// its side the two checkouts are just two path sources publishing the same
/// package name and version. The check here is positive rather than a match on
/// cargo's text: it resolves the manifest's own `path` dependencies and compares
/// the checkout they land in against [`workspace_root`], so it stays correct
/// when cargo rewords its diagnostics.
pub(super) fn explain_engine_checkout(plugin_crate_dir: &Path, error: CliError) -> CliError {
    if matches!(error, CliError::Process(_)) {
        return error;
    }
    match engine_checkout_mismatch_note(plugin_crate_dir) {
        Some(note) => CliError::Other(format!("{error}\n\n{note}")),
        None => error,
    }
}

fn engine_checkout_mismatch_note(plugin_crate_dir: &Path) -> Option<String> {
    let manifest_path = plugin_crate_dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest_path).ok()?;
    let manifest = toml::from_str::<toml::Value>(&text).ok()?;
    let cli_checkout = canonical(&workspace_root());
    let foreign = foreign_engine_checkouts(plugin_crate_dir, &manifest, &cli_checkout);
    if foreign.is_empty() {
        return None;
    }
    let label = if foreign.len() == 1 {
        "the acacia checkout"
    } else {
        "the acacia checkouts"
    };
    let foreign = foreign
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "{manifest} resolves engine crates from {label} {foreign}, but this acacia CLI was built \
         from {cli}. Every acacia checkout publishes the same engine package names and versions, so \
         cargo sees two copies of every engine crate as soon as two of them meet in one build graph. \
         Point every acacia path dependency in that manifest at {cli}, or rebuild and reinstall the \
         CLI from the checkout the plugin uses.",
        manifest = canonical(&manifest_path).display(),
        cli = cli_checkout.display(),
    ))
}

/// The distinct acacia checkouts a plugin manifest's `path` dependencies resolve
/// engine crates from, excluding `cli_checkout`.
///
/// A dependency counts as an engine crate only when `cli_checkout` carries a
/// crate of the same name under `crates/`, so a project's own path dependencies
/// are never mistaken for one.
fn foreign_engine_checkouts(
    plugin_crate_dir: &Path,
    cargo_manifest: &toml::Value,
    cli_checkout: &Path,
) -> Vec<PathBuf> {
    let Some(dependencies) = cargo_manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
    else {
        return Vec::new();
    };
    let mut checkouts = Vec::new();
    for (key, dependency) in dependencies {
        let Some(dependency) = dependency.as_table() else {
            continue;
        };
        let Some(path) = dependency.get("path").and_then(toml::Value::as_str) else {
            continue;
        };
        let package = dependency
            .get("package")
            .and_then(toml::Value::as_str)
            .unwrap_or(key);
        if !cli_checkout.join("crates").join(package).is_dir() {
            continue;
        }
        let checkout = engine_checkout_of(&canonical(&plugin_crate_dir.join(path)));
        if checkout != cli_checkout && !checkouts.contains(&checkout) {
            checkouts.push(checkout);
        }
    }
    checkouts
}

/// The checkout root a resolved engine-crate directory belongs to: the parent of
/// the `crates` directory holding it, or the directory itself when it is not
/// laid out that way.
fn engine_checkout_of(crate_dir: &Path) -> PathBuf {
    crate_dir
        .parent()
        .filter(|parent| parent.file_name() == Some(std::ffi::OsStr::new("crates")))
        .and_then(Path::parent)
        .unwrap_or(crate_dir)
        .to_path_buf()
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn plugin_command(
    ctx: &BuildContext,
    engine_root: &Path,
    plugin: &acacia_project::native_plugins::ResolvedNativePlugin,
    target_triple: &str,
) -> Result<std::process::Command, CliError> {
    let mut command = std::process::Command::new("cargo");
    command
        .arg("build")
        .arg("--target")
        .arg(target_triple)
        .current_dir(&plugin.crate_dir);
    super::cargo_jobs::apply_cargo_build_settings(&mut command);
    plugin.configure_build(&mut command, ctx.is_server());
    configure_runtime_build_env(ctx.target, target_triple, &mut command)?;
    acacia_engine_identity::toolchain::configure(&mut command, engine_root)
        .map_err(CliError::Other)?;
    Ok(command)
}

/// Whether this machine can build the embedded host a release player links its
/// crate plugins into: it can for its own target, and for Windows, which
/// cross-compiles with the same mingw wiring as the plain runtime.
fn release_host_builds_for(target: TargetPlatform, server: bool) -> bool {
    target == TargetPlatform::Windows || super::runtime::runtime_uses_host_target(target, server)
}

#[cfg(test)]
#[path = "../tests/build/native_plugins/toolchain.rs"]
mod toolchain_tests;
