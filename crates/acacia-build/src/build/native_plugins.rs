use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};

use acacia_project::native_plugins::{
    configure_native_plugin_server_build, resolve_native_plugins,
};
use acacia_scripting_core::ScriptReferenceFieldRegistry;

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    runtime_toolchain::configure_runtime_build_env,
    script_manifest_inspect::inspect_plugin_script_manifest, workspace_root, BuildContext,
    CliError,
};

pub(super) fn step_build_native_plugins(ctx: &mut BuildContext) -> Result<(), CliError> {
    ctx.script_reference_fields = ScriptReferenceFieldRegistry::new();
    ctx.native_plugin_outputs.clear();
    ctx.native_plugin_script_manifests.clear();
    ctx.embedded_native_plugins.clear();
    ctx.embedded_native_plugin = None;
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
    let embedded = release || ctx.host_kind().is_no_std();
    let profile_subdir = if release { "release" } else { "debug" };
    let target_triple = ctx.rust_target().to_string();

    if embedded && ctx.manifest.native_plugins.len() > 1 {
        return Err(CliError::Other(format!(
            "embedded hosts support exactly one native plugin because plugin ABI entry symbols share one process namespace, but {} were declared",
            ctx.manifest.native_plugins.len()
        )));
    }
    if release
        && !ctx.host_kind().is_no_std()
        && !super::runtime::runtime_uses_host_target(ctx.target, ctx.is_server())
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
    let mut embedded_plugin = None;
    let plugins = resolve_native_plugins(&ctx.project_dir, &ctx.manifest)
        .map_err(|error| CliError::Other(error.to_string()))?;
    let plugins = plugins
        .into_iter()
        .map(|plugin| {
            let carries_rust_scripts = super::cargo_graph::plugin_directly_depends_on_rust_scripts(
                &plugin.crate_dir,
                &plugin.package_name,
                &plugin.cargo_manifest,
                &target_triple,
                ctx.is_server(),
            )?;
            Ok((plugin, carries_rust_scripts))
        })
        .collect::<Result<Vec<_>, CliError>>()?;
    let script_host_count = plugins
        .iter()
        .filter(|(_, carries_rust_scripts)| *carries_rust_scripts)
        .count();
    validate_rust_script_product(
        rust_scripting_product,
        ctx.target,
        ctx.is_server(),
        script_host_count,
    )?;

    for (plugin, carries_rust_scripts) in plugins {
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
                library_name: library_name.to_string(),
                crate_dir: plugin_crate_dir,
                carries_rust_scripts,
                server_feature: super::embedded_host::plugin_declares_server_feature(parsed),
            };
            embedded_names.push(key.clone());
            eprintln!("  selected native plugin '{key}' for the embedded host cargo graph");
            if host_plugin.carries_rust_scripts {
                let (inspect_target, inspect_triple) = inspection_host(ctx, &target_triple)?;
                let artifact_lock =
                    acquire_native_plugin_build_lock(crate_dir, &inspect_triple, profile_subdir)?;
                let inspected = inspect_plugin_script_manifest(
                    &plugin,
                    inspect_target,
                    &inspect_triple,
                    profile_subdir,
                    release,
                    ctx.is_server(),
                )?;
                drop(artifact_lock);
                merge_script_reference_fields(
                    &mut ctx.script_reference_fields,
                    key,
                    &inspected.reference_fields,
                )?;
                eprintln!(
                    "  inspected native plugin '{key}' through the script manifest its own image published"
                );
            }
            embedded_plugin = Some(host_plugin);
            continue;
        }

        if !plugin.declares_cdylib() {
            return Err(CliError::Other(format!(
                "native plugin '{key}': {} [lib].crate-type must include 'cdylib' for a dev/editor build",
                crate_dir.join("Cargo.toml").display()
            )));
        }

        let artifact_lock =
            acquire_native_plugin_build_lock(crate_dir, &target_triple, profile_subdir)?;
        let mut command = std::process::Command::new("cargo");
        command
            .arg("build")
            .arg("--target")
            .arg(&target_triple)
            .current_dir(crate_dir);
        super::cargo_jobs::append_explicit_jobs(&mut command);
        configure_native_plugin_server_build(&mut command, parsed, ctx.is_server());
        configure_runtime_build_env(ctx.target, &target_triple, &mut command)?;
        let status = command.status().map_err(|e| {
            CliError::Other(format!("native plugin '{key}': failed to run cargo: {e}"))
        })?;
        if !status.success() {
            return Err(CliError::Other(format!(
                "native plugin '{key}' failed to build ({status})"
            )));
        }

        let src = native_plugin_dylib_output_path(
            crate_dir,
            library_name,
            ctx.target,
            &target_triple,
            profile_subdir,
        )?;
        let filename = dylib_filename_for_target(library_name, ctx.target)?;
        snapshot_native_plugin_artifact(&src, &plugins_out.join(&filename))
            .map_err(|error| CliError::Other(format!("native plugin '{key}': {error}")))?;
        if carries_rust_scripts {
            let inspected = inspect_plugin_script_manifest(
                &plugin,
                ctx.target,
                &target_triple,
                profile_subdir,
                release,
                ctx.is_server(),
            )?;
            merge_script_reference_fields(
                &mut ctx.script_reference_fields,
                key,
                &inspected.reference_fields,
            )?;
            // The document travels with the snapshot it describes, so a
            // consumer of the built data directory reads the plugin's scripts
            // without the plugin.
            let document = format!("{library_name}.scripts.json");
            snapshot_native_plugin_artifact(&inspected.document, &plugins_out.join(&document))
                .map_err(|error| CliError::Other(format!("native plugin '{key}': {error}")))?;
            script_manifests.insert(key.clone(), format!("plugins/{document}"));
            eprintln!("  published native plugin '{key}' scripts -> plugins/{document}");
        }
        outputs.insert(key.clone(), format!("plugins/{filename}"));
        eprintln!("  built native plugin '{key}' -> plugins/{filename}");
        drop(artifact_lock);
    }

    ctx.native_plugin_outputs = outputs;
    ctx.native_plugin_script_manifests = script_manifests;
    ctx.embedded_native_plugins = embedded_names;
    ctx.embedded_native_plugin = embedded_plugin;
    Ok(())
}

/// The key a plugin manifest declares its `acacia-dylib` dependency under, if
/// it declares one. The generated script manifest inspection crate mirrors that
/// dependency so the plugin's dylib support compiles with `std` in the image,
/// which is what the no-std host's probe used to select through `--features`.
pub(super) fn dylib_dependency_key(manifest: &toml::Value) -> Option<&str> {
    dependency_key_for_package(manifest, "acacia-dylib")
}

fn dependency_key_for_package<'a>(manifest: &'a toml::Value, package: &str) -> Option<&'a str> {
    manifest
        .get("dependencies")?
        .as_table()?
        .iter()
        .find_map(|(key, dependency)| {
            let declared_package = dependency
                .as_table()
                .and_then(|dependency| dependency.get("package"))
                .and_then(toml::Value::as_str)
                .unwrap_or(key);
            (declared_package == package).then_some(key.as_str())
        })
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
    if enabled && script_host_count != 1 {
        return Err(CliError::Other(format!(
            "Rust scripting requires exactly one script-bearing native plugin, but the resolved {graph} graph contains {script_host_count}"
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
    if !ctx.host_kind().is_no_std() {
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
    crate_dir: &Path,
    target_triple: &str,
    profile: &str,
) -> Result<File, CliError> {
    let target_dir = crate_dir.join("target");
    std::fs::create_dir_all(&target_dir)?;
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

pub(super) fn native_plugin_dylib_output_path(
    crate_dir: &Path,
    crate_name: &str,
    target: TargetPlatform,
    target_triple: &str,
    profile: &str,
) -> Result<PathBuf, CliError> {
    Ok(crate_dir
        .join("target")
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
            ))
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
