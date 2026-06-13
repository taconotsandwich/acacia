use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::BinaryCatalog;

use crate::error::CliError;
use crate::manifest::ProjectManifest;
use crate::platform::{BuildProfile, TargetPlatform};

pub struct BuildContext {
    pub project_dir: PathBuf,
    pub manifest: ProjectManifest,
    pub profile: BuildProfile,
    pub target: TargetPlatform,
    pub build_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub asset_dir: PathBuf,
    pub package_dirs: Vec<(String, PathBuf)>,
    /// W7: when true, propagate `--features server` to the cargo
    /// invocation that builds the Rust runtime. Set by the `--headless`
    /// CLI flag. See the design notes Build and Deployment.
    pub headless: bool,
    /// Output paths (data-dir-relative) for native plugin dylibs produced
    /// by `step_build_native_plugins`, keyed by manifest plugin name. Copied
    /// into `RuntimeManifest::native_plugins` by `step_write_runtime_manifest`.
    pub native_plugin_outputs: std::collections::HashMap<String, String>,
    /// RELEASE static linking (the design notes): absolute paths to the
    /// `staticlib` archives produced by `step_build_native_plugins` in release
    /// builds. Passed to the runtime link via `ACACIA_PLUGIN_STATICLIBS` so the
    /// archives are force-loaded into the host executable. Empty for dev.
    pub native_plugin_staticlibs: Vec<PathBuf>,
    /// RELEASE static linking: names (the `[native_plugins]` keys) of the
    /// statically linked plugins, written to `RuntimeManifest::static_native_plugins`
    /// so the runtime registers them with the C# resolver under `@main`.
    pub native_plugin_statics: Vec<String>,
}

impl BuildContext {
    pub fn new(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
    ) -> Result<Self, CliError> {
        Self::new_with_headless(project_dir, profile, target, false)
    }

    pub fn new_with_headless(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        headless: bool,
    ) -> Result<Self, CliError> {
        let manifest = ProjectManifest::load(project_dir)?;
        let build_dir = project_dir
            .join("build")
            .join(target.as_str())
            .join(profile.cargo_profile());
        let cache_dir = project_dir.join(".acacia-cache");
        let asset_dir = project_dir.join("assets");

        Ok(Self {
            project_dir: project_dir.to_path_buf(),
            manifest,
            profile,
            target,
            build_dir,
            cache_dir,
            asset_dir,
            package_dirs: Vec::new(),
            headless,
            native_plugin_outputs: std::collections::HashMap::new(),
            native_plugin_staticlibs: Vec::new(),
            native_plugin_statics: Vec::new(),
        })
    }
}

pub fn cmd_build(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    headless: bool,
) -> Result<(), CliError> {
    let mut ctx = BuildContext::new_with_headless(project_dir, profile, target, headless)?;

    eprintln!(
        "building {} for {} ({}{})",
        ctx.manifest.project.name,
        ctx.target.as_str(),
        ctx.profile.cargo_profile(),
        if ctx.headless { ", headless" } else { "" },
    );

    step_resolve_packages(&mut ctx)?;
    step_import(&ctx)?;
    step_merge_package_assets(&ctx)?;
    step_pack_nodes(&ctx)?;
    step_pack_content_groups(&ctx)?;
    step_generate_catalog(&ctx)?;
    step_build_native_plugins(&mut ctx)?;
    step_write_runtime_manifest(&ctx)?;
    step_copy_project_settings(&ctx)?;
    step_generate_project_audio_buses(&ctx)?;
    let scripts_dir = step_compile_csharp(&ctx)?;
    let runtime_dir = step_compile_runtime(&ctx)?;
    let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir)?;
    step_bundle(&ctx, &linked_dir)?;

    eprintln!("build output: {}", ctx.build_dir.display());
    Ok(())
}

fn step_generate_project_audio_buses(ctx: &BuildContext) -> Result<(), CliError> {
    let config_path = ctx.project_dir.join("ProjectSettings/audio_mixer.toml");
    if !config_path.exists() {
        eprintln!("step 10/14: generating project audio buses... no audio_mixer.toml, skipping");
        return Ok(());
    }

    eprintln!("step 10/14: generating project audio buses...");
    let namespace = csharp_namespace_from_project_name(&ctx.manifest.project.name);
    let output_path =
        acacia_project::scaffold::generate_project_audio_buses(&ctx.project_dir, &namespace)
            .map_err(|e| CliError::Other(e.to_string()))?;
    eprintln!("  wrote {}", output_path.display());
    Ok(())
}

fn csharp_namespace_from_project_name(name: &str) -> String {
    name.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}

fn step_resolve_packages(ctx: &mut BuildContext) -> Result<(), CliError> {
    eprintln!("step 1/14: resolving packages...");

    if ctx.manifest.packages.is_empty() {
        eprintln!("  no packages declared, skipping");
        return Ok(());
    }

    // Ensure packages are installed
    crate::pkg::cmd_pkg_install(&ctx.project_dir)?;

    // Populate package_dirs from the lockfile
    let lockfile_path = ctx.project_dir.join("packages.lock");
    if lockfile_path.exists() {
        let content = std::fs::read_to_string(&lockfile_path)?;
        let lockfile = acacia_pkg::lockfile::Lockfile::from_toml(&content)
            .map_err(|e| CliError::Other(e.to_string()))?;
        for entry in &lockfile.packages {
            let checkout_dir = ctx.project_dir.join(".acacia-packages").join(&entry.name);
            if checkout_dir.exists() {
                ctx.package_dirs.push((entry.name.clone(), checkout_dir));
            }
        }
    }

    // Also add path dependencies directly
    let overrides = acacia_pkg::local_overrides::LocalOverrides::load(&ctx.project_dir)
        .map_err(|e| CliError::Other(e.to_string()))?;
    for (name, raw_dep) in &ctx.manifest.packages {
        if let Some(path) = overrides.get(name) {
            let abs_path = if path.is_absolute() {
                path.to_path_buf()
            } else {
                ctx.project_dir.join(path)
            };
            if abs_path.exists() {
                // Replace any existing entry for this name
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        } else if let Some(path_str) = &raw_dep.path {
            let abs_path = if Path::new(path_str).is_absolute() {
                PathBuf::from(path_str)
            } else {
                ctx.project_dir.join(path_str)
            };
            if abs_path.exists() {
                ctx.package_dirs.retain(|(n, _)| n != name);
                ctx.package_dirs.push((name.clone(), abs_path));
            }
        }
    }

    eprintln!("  resolved {} packages", ctx.package_dirs.len());
    Ok(())
}

fn step_import(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2/14: importing assets...");

    if !ctx.asset_dir.exists() {
        eprintln!("  no assets/ directory, skipping import");
        return Ok(());
    }

    let platform_profile = ctx.target.platform_profile();
    let mut pipeline = ImporterRegistry::with_profile(platform_profile.clone())
        .into_pipeline_with_profile(&ctx.asset_dir, &ctx.cache_dir, platform_profile);
    pipeline.load_state()?;
    let imported = pipeline.import_all()?;
    pipeline.save_state()?;
    eprintln!("  imported {} assets", imported.len());
    Ok(())
}

fn step_merge_package_assets(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 3/14: merging package assets...");

    if ctx.package_dirs.is_empty() {
        eprintln!("  no packages, skipping");
        return Ok(());
    }

    // Load the project's asset registry.
    let registry_path = ctx.project_dir.join("assets.registry");
    let mut project_registry = if registry_path.exists() {
        let contents = std::fs::read_to_string(&registry_path)?;
        acacia_asset::AssetRegistry::from_toml(&contents)
            .map_err(|e| CliError::Other(format!("failed to load asset registry: {e}")))?
    } else {
        acacia_asset::AssetRegistry::new()
    };

    let mut total_merged = 0;

    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;

        // Load the package's asset registry.
        let pkg_registry = acacia_pkg::asset_merge::load_package_registry(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if pkg_registry.all_entries().is_empty()
            && (!manifest.exports.assets.is_empty() || !manifest.exports.scenes.is_empty())
        {
            return Err(CliError::Other(format!(
                "package '{name}' declares asset or scene exports but has no assets.registry entries"
            )));
        }

        // Validate cross-boundary asset references in the package's node files.
        let scenes_dir = dir.join("prefabs");
        let mut all_refs = Vec::new();
        if scenes_dir.exists() {
            for entry in walk_files(&scenes_dir)? {
                if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                    let content = std::fs::read_to_string(&entry)?;
                    let tree_file = acacia_node::parse_node_file(&content).map_err(|e| {
                        CliError::Other(format!("failed to parse {}: {e}", entry.display()))
                    })?;
                    for node in &tree_file.nodes {
                        let refs = acacia_pkg::asset_merge::extract_asset_refs_from_node(
                            &node.name,
                            &node.components,
                        );
                        all_refs.extend(refs);

                        // Also check instance references.
                        if let Some(instance) = &node.instance {
                            all_refs.push((node.name.clone(), instance.clone()));
                        }
                    }
                }
            }
        }

        let violations = acacia_pkg::asset_merge::validate_cross_boundary_refs(name, &all_refs);
        if !violations.is_empty() {
            let mut msg = format!(
                "package '{}' has {} cross-boundary asset reference violation(s):\n",
                name,
                violations.len()
            );
            for v in &violations {
                msg.push_str(&format!("  - {v}\n"));
            }
            return Err(CliError::Other(msg));
        }

        // Merge the package registry into the project registry.
        let entry_count = pkg_registry.all_entries().len();
        acacia_pkg::asset_merge::merge_package_assets(&mut project_registry, name, &pkg_registry);
        total_merged += entry_count;

        eprintln!("  merged {entry_count} assets from package '{name}'");
    }

    // Write the merged registry to the staging area for downstream steps.
    if total_merged > 0 {
        let staging_dir = ctx.build_dir.join("data");
        std::fs::create_dir_all(&staging_dir)?;
        let merged_toml = project_registry
            .to_toml()
            .map_err(|e| CliError::Other(format!("failed to serialize merged registry: {e}")))?;
        std::fs::write(staging_dir.join("merged_assets.registry"), merged_toml)?;
    }

    eprintln!("  merged {total_merged} package assets total");
    Ok(())
}

fn step_pack_nodes(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 4/14: packing nodes...");

    let trees_dir = ctx.asset_dir.join("scenes");
    if !trees_dir.exists() {
        eprintln!("  no scenes/ directory, skipping");
        return Ok(());
    }

    let data_trees_dir = ctx.build_dir.join("data/scenes");
    std::fs::create_dir_all(&data_trees_dir)?;

    let mut count = 0;
    for entry in walk_files(&trees_dir)? {
        if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
            let content = std::fs::read_to_string(&entry)?;
            let tree_file = acacia_node::parse_node_file(&content).map_err(|e| {
                CliError::Other(format!("failed to parse {}: {e}", entry.display()))
            })?;
            let relative = entry.strip_prefix(&trees_dir).unwrap_or(&entry);
            let mut out_path = data_trees_dir.join(relative);
            out_path.set_extension("bin");
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bin = acacia_node::binary::write_binary(&tree_file)
                .map_err(|e| CliError::Other(format!("failed to pack {}: {e}", entry.display())))?;
            std::fs::write(&out_path, &bin)?;
            count += 1;
        }
    }

    eprintln!("  packed {count} nodes");
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RuntimeManifest {
    project_name: String,
    startup_scene: Option<String>,
    startup_node_bin: Option<String>,
    max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    persistence_integrity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    persistence_secret_key_env: Option<String>,
    #[serde(default)]
    plugins: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    project_settings: Vec<String>,
    /// Project-configured isometric sort angle in degrees. When `Some`,
    /// the runtime installs `IsometricProjection::from_angle_degrees(angle)`
    /// before `SpritePlugin` runs. When `None`, the renderer falls back to
    /// the default `x + y` formula.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    isometric_angle: Option<f32>,
    /// RELEASE static linking (the design notes): names of native plugins
    /// force-linked into the host executable. The runtime registers each with
    /// the C# DllImport resolver under the `@main` sentinel. Empty for dev
    /// builds (which use the `native_plugins` dylib map instead). Listed before
    /// the `native_plugins` table so the table stays last in the TOML.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    static_native_plugins: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    native_plugins: std::collections::HashMap<String, String>,
}

fn step_build_native_plugins(ctx: &mut BuildContext) -> Result<(), CliError> {
    eprintln!("step 7/14: building native plugins...");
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
    let release = ctx.profile.cargo_profile() == "release";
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
                .arg("staticlib")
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
        }
        configure_runtime_build_env(ctx.target, &mut command)?;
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
            let abs = std::fs::canonicalize(&archive).unwrap_or(archive);
            staticlibs.push(abs);
            statics.push(key.clone());
            eprintln!("  built native plugin '{key}' as staticlib ({filename})");
        } else {
            let src =
                native_plugin_dylib_output_path(&crate_dir, pkg_name, ctx.target, profile_subdir);
            let filename = dylib_filename_for_target(pkg_name, ctx.target);
            std::fs::copy(&src, plugins_out.join(&filename)).map_err(|e| {
                CliError::Other(format!(
                    "native plugin '{key}': failed to copy {} -> plugins/{filename}: {e}",
                    src.display()
                ))
            })?;
            outputs.insert(key.clone(), format!("plugins/{filename}"));
            eprintln!("  built native plugin '{key}' -> plugins/{filename}");
        }
    }

    ctx.native_plugin_outputs = outputs;
    ctx.native_plugin_staticlibs = staticlibs;
    ctx.native_plugin_statics = statics;
    Ok(())
}

fn native_plugin_dylib_output_path(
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

fn native_plugin_staticlib_output_path(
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
fn dylib_filename_for_target(crate_name: &str, target: TargetPlatform) -> String {
    let lib_name = crate_name.replace('-', "_");
    match target {
        TargetPlatform::Windows => format!("{lib_name}.dll"),
        TargetPlatform::MacOS | TargetPlatform::Ios => format!("lib{lib_name}.dylib"),
        TargetPlatform::Linux | TargetPlatform::Android => format!("lib{lib_name}.so"),
        TargetPlatform::Web => unreachable!("web target does not build native plugin dylibs"),
    }
}

/// Platform-specific filename of a Rust `staticlib` archive for `crate_name`.
/// `cargo rustc --crate-type staticlib` writes `lib<name>.a` on Unix-like
/// targets and `<name>.lib` on Windows (MSVC), with `-` replaced by `_`.
fn staticlib_filename_for_target(crate_name: &str, target: TargetPlatform) -> String {
    let lib_name = crate_name.replace('-', "_");
    match target {
        TargetPlatform::Windows => format!("{lib_name}.lib"),
        TargetPlatform::Linux
        | TargetPlatform::MacOS
        | TargetPlatform::Android
        | TargetPlatform::Ios => format!("lib{lib_name}.a"),
        TargetPlatform::Web => unreachable!("web target does not build native plugin staticlibs"),
    }
}

fn step_write_runtime_manifest(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 8/14: writing runtime metadata...");

    let data_dir = ctx.build_dir.join("data");
    std::fs::create_dir_all(&data_dir)?;
    let startup_scene = ctx.manifest.build.startup_scene.clone();
    let startup_node_bin = startup_scene
        .as_deref()
        .and_then(packed_node_path_for_startup_scene);
    let persistence_encryption = ctx
        .manifest
        .persistence
        .encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_integrity = ctx
        .manifest
        .persistence
        .integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()
        .map_err(|err| CliError::Other(err.to_string()))?;
    let persistence_secret_key_env = ctx
        .manifest
        .persistence
        .secret_key_env
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if (persistence_encryption != acacia_asset::persistence::PersistenceEncryption::None
        || persistence_integrity != acacia_asset::persistence::PersistenceIntegrity::None)
        && persistence_secret_key_env.is_none()
    {
        return Err(CliError::Other(
            "persistence protection requires secret_key_env".to_string(),
        ));
    }

    let manifest = RuntimeManifest {
        project_name: ctx.manifest.project.name.clone(),
        startup_scene,
        startup_node_bin,
        max_save_slots: ctx.manifest.persistence.max_save_slots,
        persistence_encryption: persistence_encryption.as_str().to_string(),
        persistence_integrity: persistence_integrity.as_str().to_string(),
        persistence_secret_key_env,
        plugins: ctx.manifest.plugins.resolved(),
        project_settings: collect_project_settings_manifest_paths(ctx)?,
        isometric_angle: ctx.manifest.rendering_2d.isometric_angle,
        static_native_plugins: ctx.native_plugin_statics.clone(),
        native_plugins: ctx.native_plugin_outputs.clone(),
    };
    let toml = toml::to_string_pretty(&manifest)
        .map_err(|e| CliError::Other(format!("failed to serialize runtime metadata: {e}")))?;
    std::fs::write(data_dir.join("runtime.toml"), toml)?;
    Ok(())
}

fn collect_project_settings_manifest_paths(ctx: &BuildContext) -> Result<Vec<String>, CliError> {
    let src_dir = ctx.project_dir.join("ProjectSettings");
    if !src_dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut paths = Vec::new();
    for entry in std::fs::read_dir(&src_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
            continue;
        }
        if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
            paths.push(format!("ProjectSettings/{file_name}"));
        }
    }
    paths.sort();
    Ok(paths)
}

/// Stage `<project>/ProjectSettings/*.acaciadata` into `<build>/data/ProjectSettings/`
/// so the runtime can apply project settings (e.g. the InputSettings action
/// map) at boot. The runtime's `load_all_settings` scans
/// `<data_dir>/ProjectSettings/`, and `step_link` copies `build/data` into the
/// staged payload, so this is where authored bindings need to land. Only
/// `.acaciadata` files are copied; other ProjectSettings artifacts (e.g.
/// `audio_mixer.toml`) are consumed by their own build steps.
fn step_copy_project_settings(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 9/14: staging project settings...");

    let src_dir = ctx.project_dir.join("ProjectSettings");
    if !src_dir.is_dir() {
        eprintln!("  no ProjectSettings/ directory, skipping");
        return Ok(());
    }

    let dst_dir = ctx.build_dir.join("data/ProjectSettings");
    std::fs::create_dir_all(&dst_dir)?;

    let mut count = 0;
    for entry in std::fs::read_dir(&src_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
            continue;
        }
        if let Some(file_name) = path.file_name() {
            std::fs::copy(&path, dst_dir.join(file_name))?;
            count += 1;
        }
    }

    eprintln!("  staged {count} project settings files");
    Ok(())
}

fn packed_node_path_for_startup_scene(path: &str) -> Option<String> {
    let source = Path::new(path);
    if source.extension().and_then(|value| value.to_str()) != Some("acacia") {
        return None;
    }

    let relative = source
        .strip_prefix("assets/scenes")
        .or_else(|_| source.strip_prefix("Assets/Scenes"))
        .or_else(|_| source.strip_prefix("scenes"))
        .unwrap_or_else(|_| {
            source
                .file_name()
                .map(Path::new)
                .unwrap_or_else(|| Path::new("main.acacia"))
        });
    let mut packed = PathBuf::from("scenes").join(relative);
    packed.set_extension("bin");
    Some(packed.to_string_lossy().replace('\\', "/"))
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}

// ---------------------------------------------------------------------------
// Content group file format
// ---------------------------------------------------------------------------

const GROUP_MAGIC: [u8; 4] = *b"AGRP";
const GROUP_VERSION: u32 = 1;

fn parse_compression(group_name: &str, s: &str) -> Result<Compression, CliError> {
    match s.trim().to_lowercase().as_str() {
        "" | "lz4" => Ok(Compression::Lz4),
        "none" => Ok(Compression::None),
        "zstd" => Ok(Compression::Zstd),
        other => Err(CliError::Other(format!(
            "content group '{group_name}' has invalid compression '{other}'; expected 'lz4', 'zstd', 'none', or empty for the default"
        ))),
    }
}

/// Derive a simple type name from the file extension of the asset's source path.
fn type_name_from_path(path: &str) -> &str {
    let path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    match path.rsplit('.').next().unwrap_or("") {
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif"
        | "tiff" => "Texture",
        "glb" | "gltf" | "obj" | "fbx" => "Mesh",
        "wav" | "ogg" | "mp3" | "flac" => "AudioClip",
        "acmorph" | "morph" => "MorphTargetData",
        "acacia" => "Node",
        "txt" | "json" | "toml" | "yaml" => "TextAsset",
        _ => "BinaryAsset",
    }
}

fn type_name_for_registry_entry(
    path: &str,
    explicit: Option<&str>,
    cache_file: &Path,
) -> Result<String, CliError> {
    if let Some(type_name) = explicit {
        if type_name.trim().is_empty() {
            return Err(CliError::Other(format!(
                "asset '{path}' has an empty registry type_name"
            )));
        }
        return Ok(type_name.to_string());
    }
    if path
        .split_once('#')
        .map(|(path, _)| path)
        .unwrap_or(path)
        .ends_with(".acaciadata")
    {
        // A registry entry may predate type_name capture (e.g. scaffold-written
        // path-only entries). The authoritative type is the `.acaciadata`
        // `type = "..."` header, which the copy importer also reads; the cache
        // file is a verbatim copy, so derive the type from it rather than failing.
        if let Some(type_name) = acacia_asset::read_acaciadata_type_header(cache_file) {
            if !type_name.trim().is_empty() {
                return Ok(type_name);
            }
        }
        return Err(CliError::Other(format!(
            "asset '{path}' is .acaciadata but has no registry type_name and no `type` header"
        )));
    }
    Ok(type_name_from_path(path).to_string())
}

/// Index of cache files by [`AssetId`]. Built with one `read_dir` per
/// profile root so content-group packing does `O(1)` per-asset lookup
/// instead of repeatedly scanning large cache directories.
struct CacheFileIndex {
    by_id: std::collections::HashMap<AssetId, PathBuf>,
}

impl CacheFileIndex {
    fn build(cache_dir: &Path, primary_profile: &str) -> Result<Self, CliError> {
        let mut roots: Vec<PathBuf> = Vec::new();
        roots.push(cache_dir.join(primary_profile));
        if cache_dir.exists() {
            for entry in std::fs::read_dir(cache_dir)? {
                let entry = entry?;
                if entry.path().is_dir() && entry.file_name() != primary_profile {
                    roots.push(entry.path());
                }
            }
        }
        roots.push(cache_dir.to_path_buf());

        // Profile-precedence: later roots only fill in misses, so the target
        // profile wins. Within a single root, prefer `.bin` over sibling
        // outputs to preserve the legacy extension choice.
        let mut by_id: std::collections::HashMap<AssetId, PathBuf> =
            std::collections::HashMap::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            let read = match std::fs::read_dir(&root) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let mut root_entries: std::collections::HashMap<AssetId, PathBuf> =
                std::collections::HashMap::new();
            for entry in read {
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                // Filenames are `<asset_id>.<ext>` — the asset id is
                // the prefix up to the first `.`. UUIDs never contain
                // `.`, so a single split is enough.
                let Some((id_str, _ext)) = name.split_once('.') else {
                    continue;
                };
                let Ok(id) = id_str.parse::<AssetId>() else {
                    continue;
                };
                if by_id.contains_key(&id) {
                    continue;
                }
                // Prefer `.bin` over other extensions inside this root to
                // keep parity with the prior code that returned `.bin`
                // immediately on a hit.
                let prefer = name.ends_with(".bin");
                match root_entries.get(&id) {
                    Some(existing) if !prefer => {
                        let _ = existing;
                        continue;
                    }
                    _ => {
                        root_entries.insert(id, path);
                    }
                }
            }
            for (id, path) in root_entries {
                by_id.entry(id).or_insert(path);
            }
        }
        Ok(CacheFileIndex { by_id })
    }

    fn lookup(&self, asset_id: AssetId) -> Option<PathBuf> {
        self.by_id.get(&asset_id).cloned()
    }
}

/// Write a single `.group` file and return catalog entries for the
/// assets it contains.
fn write_group_file(
    group_id: GroupId,
    group_name: &str,
    compression: Compression,
    assets: &[(AssetId, String, String, Vec<u8>)],
    output_dir: &Path,
    asset_labels: &HashMap<String, Vec<AssetId>>,
) -> Result<(PathBuf, Vec<CatalogEntry>), CliError> {
    let filename = format!("{group_name}.group");
    let out_path = output_dir.join(&filename);

    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(&GROUP_MAGIC);
    buf.extend_from_slice(&GROUP_VERSION.to_le_bytes());
    buf.extend_from_slice(&(assets.len() as u32).to_le_bytes());
    buf.push(match compression {
        Compression::None => 0,
        Compression::Lz4 => 1,
        Compression::Zstd => 2,
    });

    let mut entries = Vec::new();
    let mut offset: u64 = 0;

    for (asset_id, source_path, type_name, raw_data) in assets {
        let compressed = acacia_loader::compress(raw_data, compression)?;
        let uncompressed_size = raw_data.len() as u32;
        let compressed_size = compressed.len() as u32;

        buf.extend_from_slice(asset_id.uuid().as_bytes());
        buf.extend_from_slice(&compressed_size.to_le_bytes());
        buf.extend_from_slice(&compressed);

        let mut labels_for_asset = Vec::new();
        for (label, ids) in asset_labels {
            if ids.contains(asset_id) {
                labels_for_asset.push(label.clone());
            }
        }
        labels_for_asset.sort();

        entries.push(CatalogEntry {
            asset_id: *asset_id,
            type_name: type_name.clone(),
            content_group: group_id,
            offset,
            compressed_size,
            uncompressed_size,
            dependencies: Vec::new(),
            keys: vec![source_path.clone()],
            labels: labels_for_asset,
        });

        offset += 16 + 4 + compressed_size as u64;
    }

    std::fs::write(&out_path, &buf)?;
    Ok((out_path, entries))
}

fn step_pack_content_groups(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 5/14: packing content groups...");

    let groups_dir = ctx.build_dir.join("data/groups");
    std::fs::create_dir_all(&groups_dir)?;

    let content_groups = &ctx.manifest.assets.content_groups;
    let label_map = &ctx.manifest.assets.labels;

    // Load the asset registry so we can look up source paths by AssetId.
    let registry_path = ctx.project_dir.join("assets.registry");
    let registry = if registry_path.exists() {
        let contents = std::fs::read_to_string(&registry_path)?;
        acacia_asset::AssetRegistry::from_toml(&contents)
            .map_err(|e| CliError::Other(format!("failed to load asset registry: {e}")))?
    } else {
        acacia_asset::AssetRegistry::new()
    };

    // Build the cache-file index once. A naive per-asset `read_dir`
    // scan is O(N*M) and dominates the build for projects with many
    // assets (Flare's catalog has ~86k entries × ~17k assets = ~1.5B
    // stat calls without the index).
    let platform_profile = ctx.target.platform_profile();
    let cache_index = CacheFileIndex::build(&ctx.cache_dir, &platform_profile.name)?;

    // Resolve which AssetIds belong to each content group.
    let mut assigned: HashSet<AssetId> = HashSet::new();
    let mut all_entries: Vec<CatalogEntry> = Vec::new();
    let mut all_groups: Vec<GroupDescriptor> = Vec::new();
    let mut next_group_id: u32 = 1;

    // Sort group names for deterministic output.
    let mut sorted_group_names: Vec<&String> = content_groups.keys().collect();
    sorted_group_names.sort();

    for group_name in &sorted_group_names {
        let config = &content_groups[*group_name];
        let compression = parse_compression(group_name.as_str(), &config.compression)?;
        let group_id = GroupId(next_group_id);
        next_group_id += 1;

        // Collect asset IDs from all labels this group references.
        let mut group_asset_ids: Vec<AssetId> = Vec::new();
        for label_name in &config.labels {
            if let Some(ids) = label_map.get(label_name) {
                for id in ids {
                    if !group_asset_ids.contains(id) {
                        group_asset_ids.push(*id);
                    }
                }
            }
        }

        // Read imported bytes for each asset.
        let mut assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
        for asset_id in &group_asset_ids {
            let Some(cache_file) = cache_index.lookup(*asset_id) else {
                return Err(CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but no imported cache file exists"
                )));
            };
            let entry = registry.lookup(*asset_id).ok_or_else(|| {
                CliError::Other(format!(
                    "content group '{group_name}' references asset {asset_id} but assets.registry has no matching entry"
                ))
            })?;
            let data = std::fs::read(&cache_file)?;
            let type_name =
                type_name_for_registry_entry(&entry.path, entry.type_name.as_deref(), &cache_file)?;
            assets.push((*asset_id, entry.path.clone(), type_name, data));
            assigned.insert(*asset_id);
        }

        if assets.is_empty() {
            continue;
        }

        let filename = format!("{group_name}.group");
        let (_, entries) = write_group_file(
            group_id,
            group_name,
            compression,
            &assets,
            &groups_dir,
            label_map,
        )?;

        all_groups.push(GroupDescriptor {
            id: group_id,
            file: format!("groups/{filename}"),
            compression,
            always_loaded: config.always_loaded,
        });
        all_entries.extend(entries);

        eprintln!(
            "  group '{}': {} assets, compression={:?}",
            group_name,
            assets.len(),
            compression,
        );
    }

    // Collect unassigned assets into `default` group.
    let mut default_assets: Vec<(AssetId, String, String, Vec<u8>)> = Vec::new();
    for entry in registry.all_entries() {
        if assigned.contains(&entry.id) {
            continue;
        }
        if let Some(cache_file) = cache_index.lookup(entry.id) {
            let data = std::fs::read(&cache_file)?;
            let type_name =
                type_name_for_registry_entry(&entry.path, entry.type_name.as_deref(), &cache_file)?;
            default_assets.push((entry.id, entry.path.clone(), type_name, data));
        }
    }

    if !default_assets.is_empty() {
        let group_id = GroupId(next_group_id);
        let filename = "default.group";

        let (_, entries) = write_group_file(
            group_id,
            "default",
            Compression::Lz4,
            &default_assets,
            &groups_dir,
            label_map,
        )?;

        all_groups.push(GroupDescriptor {
            id: group_id,
            file: format!("groups/{filename}"),
            compression: Compression::Lz4,
            always_loaded: false,
        });
        all_entries.extend(entries);

        eprintln!("  group 'default': {} assets", default_assets.len());
    }

    // Store entries and groups in the build dir for the catalog step to pick up.
    let catalog_staging = ctx.build_dir.join("data/.catalog_staging");
    std::fs::create_dir_all(&catalog_staging)?;

    let entries_toml = toml::to_string(&CatalogStaging {
        entries: all_entries,
        groups: all_groups,
    })
    .map_err(|e| CliError::Other(format!("failed to serialize catalog staging: {e}")))?;
    std::fs::write(catalog_staging.join("staging.toml"), entries_toml)?;

    eprintln!("  content group packing complete");
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CatalogStaging {
    #[serde(default)]
    entries: Vec<CatalogEntry>,
    #[serde(default)]
    groups: Vec<GroupDescriptor>,
}

fn step_generate_catalog(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 6/14: generating catalog...");

    let data_dir = ctx.build_dir.join("data");
    let staging_path = data_dir.join(".catalog_staging/staging.toml");

    if !staging_path.exists() {
        eprintln!("  no catalog staging data, skipping");
        return Ok(());
    }

    let staging_content = std::fs::read_to_string(&staging_path)?;
    let staging: CatalogStaging = toml::from_str(&staging_content)
        .map_err(|e| CliError::Other(format!("failed to parse catalog staging: {e}")))?;

    // Write binary catalog.
    let catalog_bytes = BinaryCatalog::encode(&staging.entries, &staging.groups);
    std::fs::write(data_dir.join("catalog.bin"), &catalog_bytes)?;

    // For debug builds, also write a human-readable TOML catalog.
    if ctx.profile == BuildProfile::Dev {
        let toml_content = toml::to_string_pretty(&staging)
            .map_err(|e| CliError::Other(format!("failed to serialize catalog TOML: {e}")))?;
        std::fs::write(data_dir.join("catalog.toml"), toml_content)?;
        eprintln!("  wrote catalog.toml (debug)");
    }

    // Clean up staging.
    let _ = std::fs::remove_dir_all(data_dir.join(".catalog_staging"));

    eprintln!(
        "  catalog generated: {} entries, {} groups",
        staging.entries.len(),
        staging.groups.len(),
    );
    Ok(())
}

fn step_compile_csharp(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    eprintln!("step 11/14: compiling C#...");

    let output_dir = if ctx.target == TargetPlatform::Web {
        ctx.build_dir.join("scripts-web")
    } else {
        ctx.build_dir.join("scripts-native")
    };

    let scripts_dir = ctx.asset_dir.join("scripts");
    let csproj = find_csproj(&scripts_dir);

    if ctx.target == TargetPlatform::Web {
        if let Some(csproj) = csproj {
            refresh_project_directory_build_props(&ctx.project_dir)?;
            build_web_csharp_project(ctx, &csproj, &output_dir)?;
            eprintln!("  browser-wasm script build complete");
        } else {
            eprintln!("  no .csproj found in assets/scripts/, skipping");
            std::fs::create_dir_all(&output_dir)?;
        }
        ensure_web_has_no_package_script_exports(ctx)?;
        return Ok(output_dir);
    }

    let Some(csproj) = csproj else {
        eprintln!("  no .csproj found in assets/scripts/, skipping");
        std::fs::create_dir_all(&output_dir)?;
        return Ok(output_dir);
    };

    refresh_project_directory_build_props(&ctx.project_dir)?;

    if !ctx.profile.uses_nativeaot() {
        build_coreclr_project(
            &csproj,
            &output_dir,
            "Debug",
            &ctx.cache_dir.join("field-scanner/project"),
        )?;
        eprintln!("  CoreCLR script build complete");
    } else {
        // Inject Directory.Build.targets so the user game csproj gets the
        // Acacia source generator (and thus GeneratedRuntimeBootstrap with the
        // FFI exports). Without this the user assembly has no [UnmanagedCallersOnly]
        // surface and `dlsym(library, "acacia_managed_init")` from the Rust
        // host returns null.
        ensure_source_generator_dll()?;
        let injected_targets = inject_source_generator_targets(&csproj)?;
        let builder = acacia_scripting_build::NativeAotBuilder::new(&csproj)
            .output_dir(&output_dir)
            .configuration("Release")
            .runtime_identifier(ctx.target.dotnet_rid());
        let result = builder.build();
        injected_targets.cleanup()?;
        result?;
        // The NativeAOT publish emits only the native GameAssembly.dylib into
        // `output_dir`; there is no IL assembly there for Acacia.FieldScanner to
        // reflect over. Produce one with a lightweight CoreCLR build of the same
        // csproj (mirroring `build_coreclr_project`) and scan it so `field_map.bin`
        // lands in `output_dir` for step_link to stage. Unlike the browser path,
        // the NativeAOT runtime loader hard-requires field_map.bin, so this is
        // required, not best-effort.
        generate_field_map_for_nativeaot(
            &csproj,
            &output_dir,
            &ctx.cache_dir.join("field-scanner/il"),
            &ctx.cache_dir.join("field-scanner/project"),
        )?;
        eprintln!("  NativeAOT compilation complete");
    }

    // Compile package scripts
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;

        let patterns = &manifest.exports.scripts;
        if patterns.is_empty() {
            continue;
        }

        let scripts = acacia_pkg::csharp::collect_package_scripts(dir, patterns)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if scripts.is_empty() {
            return Err(CliError::Other(format!(
                "package '{name}' declares script exports but no C# scripts matched"
            )));
        }

        let assembly_name = acacia_pkg::csharp::package_assembly_name(name);
        eprintln!(
            "  package '{name}': compiling {} scripts -> {assembly_name}.dll",
            scripts.len()
        );

        // Find .csproj in the package's dotnet directory
        let dotnet_dir = dir.join(format!("dotnet/{assembly_name}"));
        let pkg_csproj = find_csproj(&dotnet_dir);

        let Some(pkg_csproj) = pkg_csproj else {
            return Err(CliError::Other(format!(
                "package '{name}' declares script exports but no .csproj was found in {}",
                dotnet_dir.display()
            )));
        };

        if !ctx.profile.uses_nativeaot() {
            let package_output_dir = output_dir.join(&assembly_name);
            build_coreclr_project(
                &pkg_csproj,
                &package_output_dir,
                "Debug",
                &ctx.cache_dir
                    .join("field-scanner/packages")
                    .join(&assembly_name),
            )?;
        } else {
            let builder = acacia_scripting_build::NativeAotBuilder::new(&pkg_csproj)
                .output_dir(&output_dir)
                .configuration("Release")
                .runtime_identifier(ctx.target.dotnet_rid());
            builder.build()?;
            run_field_scanner_if_assembly_exists(
                &pkg_csproj,
                &output_dir,
                &ctx.cache_dir
                    .join("field-scanner/packages")
                    .join(&assembly_name),
            )?;
        }

        eprintln!("  package '{name}': compiled {assembly_name}.dll");
    }

    Ok(output_dir)
}

fn ensure_web_has_no_package_script_exports(ctx: &BuildContext) -> Result<(), CliError> {
    for (name, dir) in &ctx.package_dirs {
        let manifest = acacia_pkg::manifest::PackageManifest::load(dir)
            .map_err(|e| CliError::Other(e.to_string()))?;
        if !manifest.exports.scripts.is_empty() {
            return Err(CliError::Other(format!(
                "web target does not support package script exports yet: package '{name}'"
            )));
        }
    }

    Ok(())
}

fn refresh_project_directory_build_props(project_dir: &Path) -> Result<(), CliError> {
    let paths = match crate::new_project::resolve_engine_paths() {
        Some(paths) => paths,
        None => {
            ensure_engine_dll_for_scripts()?;
            crate::new_project::resolve_engine_paths().ok_or_else(|| {
                CliError::Other(
                    "Acacia.Engine.dll not found; build dotnet/Acacia/Engine or set ACACIA_ENGINE_DIR"
                        .to_string(),
                )
            })?
        }
    };
    acacia_project::scaffold::generate_directory_build_props(project_dir, &paths)
        .map_err(|err| CliError::Other(err.to_string()))
}

fn ensure_engine_dll_for_scripts() -> Result<(), CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    if !csproj.exists() {
        return Ok(());
    }
    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Debug")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for Acacia.Engine: {err}"
            ))
        })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }
    Ok(())
}

fn build_coreclr_project(
    csproj: &Path,
    output_dir: &Path,
    configuration: &str,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    std::fs::create_dir_all(output_dir)?;

    // The script csproj only needs to reference Acacia.Engine -- we silently
    // attach the source generator here so the user's project doesn't have
    // to know about engine-internal analyzers. Without this the FieldScanner
    // step downstream fails with "Generated ECS field manifest not found".
    let injected_targets = inject_source_generator_targets(csproj)?;

    let build_status = std::process::Command::new("dotnet")
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .output();

    // Always tear down the injected targets file before propagating errors.
    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(csproj, output_dir, field_scan_output_dir, true)
}

fn build_web_csharp_project(
    ctx: &BuildContext,
    csproj: &Path,
    output_dir: &Path,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;

    ensure_source_generator_dll()?;
    let (bridge_c, bridge_js, host_js, browser_exports_cs) = write_web_bridge_artifacts(ctx)?;
    let configuration = match ctx.profile {
        BuildProfile::Dev => "Debug",
        BuildProfile::Release => "Release",
    };
    let browser_engine_dll = build_browser_engine_dll(ctx, configuration)?;
    let injected_targets = inject_source_generator_targets_with_extra_compile(
        csproj,
        Some(&browser_exports_cs),
        Some(&browser_engine_dll),
    )?;

    let publish_output = std::process::Command::new("dotnet")
        .arg("publish")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-r")
        .arg(ctx.target.dotnet_rid())
        .arg("-o")
        .arg(output_dir)
        .arg("--nologo")
        .arg("-p:WasmAppHost=false")
        .arg("-p:OutputType=Exe")
        .arg("-p:StartupObject=Acacia.Engine.GeneratedRuntimeBootstrap")
        .arg("-p:InvariantGlobalization=true")
        .arg("-p:UsingMicrosoftNETSdkWebAssembly=true")
        .arg("-p:WasmBuildNative=true")
        .arg(format!("-p:WasmMainJSPath={}", host_js.display()))
        .arg("-p:AcaciaBrowser=true")
        .arg(format!("-p:AcaciaWebBridgeC={}", bridge_c.display()))
        .output();

    // Always tear down the injected targets file before propagating errors, so
    // a cleanup failure can't mask the actual publish error (matches the
    // build_coreclr_project path).
    let _ = injected_targets.cleanup();
    let output = publish_output
        .map_err(|e| CliError::Other(format!("failed to run dotnet publish: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish browser-wasm failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    stage_relinked_browser_native_assets(ctx, output_dir, configuration)?;
    generate_field_map_from_debug_il(
        csproj,
        output_dir,
        &ctx.cache_dir.join("field-scanner/browser-il"),
        &ctx.cache_dir.join("field-scanner/browser"),
    )?;
    let assembly_name = managed_assembly_name(csproj);
    write_dotnet_boot_config(output_dir, &assembly_name)?;
    write_web_managed_config(output_dir, &assembly_name)?;
    std::fs::copy(&bridge_js, output_dir.join("acacia_web_bridge.js"))?;
    Ok(())
}

fn stage_relinked_browser_native_assets(
    ctx: &BuildContext,
    output_dir: &Path,
    configuration: &str,
) -> Result<(), CliError> {
    let obj_root = ctx.cache_dir.join("scripts/obj");
    let mut wasm_candidates = Vec::new();
    if obj_root.exists() {
        for path in walk_files(&obj_root)? {
            if path.file_name() == Some(OsStr::new("dotnet.native.wasm"))
                && is_browser_publish_native_asset(&path, configuration)
            {
                wasm_candidates.push(path);
            }
        }
    }

    if wasm_candidates.len() != 1 {
        let found = wasm_candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("\n  ");
        return Err(CliError::Other(format!(
            "browser-wasm publish did not produce exactly one relinked dotnet.native.wasm for {configuration}; found {}{}",
            wasm_candidates.len(),
            if found.is_empty() {
                String::new()
            } else {
                format!(":\n  {found}")
            }
        )));
    }

    let native_dir = wasm_candidates[0].parent().ok_or_else(|| {
        CliError::Other("relinked browser native asset has no parent".to_string())
    })?;
    for name in ["dotnet.native.wasm", "dotnet.native.js"] {
        let src = native_dir.join(name);
        if !src.exists() {
            return Err(CliError::Other(format!(
                "browser-wasm publish did not produce required relinked native asset {}",
                src.display()
            )));
        }
        std::fs::copy(&src, output_dir.join(name))?;
    }

    let symbols_src = native_dir.join("dotnet.native.js.symbols");
    let symbols_dst = output_dir.join("dotnet.native.js.symbols");
    if symbols_src.exists() {
        std::fs::copy(symbols_src, symbols_dst)?;
    } else if symbols_dst.exists() {
        std::fs::remove_file(symbols_dst)?;
    }

    Ok(())
}

fn is_browser_publish_native_asset(path: &Path, configuration: &str) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent.file_name() != Some(OsStr::new("for-publish")) {
        return false;
    }
    let Some(wasm_dir) = parent.parent() else {
        return false;
    };
    if wasm_dir.file_name() != Some(OsStr::new("wasm")) {
        return false;
    }
    path.components()
        .any(|component| component.as_os_str() == OsStr::new(configuration))
        && path
            .components()
            .any(|component| component.as_os_str() == OsStr::new("browser-wasm"))
}

fn build_browser_engine_dll(ctx: &BuildContext, configuration: &str) -> Result<PathBuf, CliError> {
    let csproj = workspace_root().join("dotnet/Acacia/Engine/Acacia.Engine.csproj");
    let output_dir = ctx.build_dir.join("engine-browser");
    if output_dir.exists() {
        std::fs::remove_dir_all(&output_dir)?;
    }
    std::fs::create_dir_all(&output_dir)?;

    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(&output_dir)
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .arg("-p:AcaciaBrowser=true")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke browser Acacia.Engine build: {err}"
            ))
        })?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }

    let dll = output_dir.join("Acacia.Engine.dll");
    if !dll.exists() {
        return Err(CliError::Other(format!(
            "browser Acacia.Engine build did not produce {}",
            dll.display()
        )));
    }
    Ok(dll)
}

fn write_web_bridge_artifacts(
    ctx: &BuildContext,
) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), CliError> {
    let api_dir = workspace_root().join("crates/acacia-bindgen/api");
    let model = acacia_bindgen::ApiModel::load_dir(&api_dir)
        .map_err(|err| CliError::Other(format!("failed to load Acacia API model: {err}")))?;

    let bridge_dir = ctx.cache_dir.join("web-bridge");
    std::fs::create_dir_all(&bridge_dir)?;
    let c_path = bridge_dir.join("acacia_web_bridge.c");
    let js_path = bridge_dir.join("acacia_web_bridge.js");
    let host_js_path = bridge_dir.join("acacia_web_host.js");
    let browser_exports_cs_path = bridge_dir.join("AcaciaBrowserExports.g.cs");
    std::fs::write(
        &c_path,
        acacia_bindgen::emit_web_bridge::emit_web_bridge_c(&model),
    )?;
    std::fs::write(
        &js_path,
        acacia_bindgen::emit_web_bridge::emit_web_bridge_js(&model),
    )?;
    std::fs::write(&host_js_path, "export {};\n")?;
    std::fs::write(&browser_exports_cs_path, emit_web_browser_exports_cs())?;
    Ok((c_path, js_path, host_js_path, browser_exports_cs_path))
}

fn emit_web_browser_exports_cs() -> &'static str {
    r#"// <auto-generated/>
#nullable enable
using System.Runtime.InteropServices.JavaScript;

namespace Acacia.Engine
{
    public static partial class BrowserManagedExports
    {
        [JSExport]
        public static int BrowserInitializeForAcaciaHost() => GeneratedRuntimeBootstrap.InitializeForAcaciaBrowserHostManaged();

        [JSExport]
        public static void BrowserOnAwake([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.InvokeAwake(U64(gcHandle), U64(entityBits));

        [JSExport]
        public static void BrowserOnEnable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.InvokeEnable(U64(gcHandle), U64(entityBits));

        [JSExport]
        public static void BrowserOnDisable([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.InvokeDisable(U64(gcHandle), U64(entityBits));

        [JSExport]
        public static void BrowserOnStart([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.InvokeStart(U64(gcHandle), U64(entityBits));

        [JSExport]
        public static void BrowserOnUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) =>
            ScriptBridge.InvokeUpdate(U64(gcHandle), U64(entityBits), deltaTime);

        [JSExport]
        public static void BrowserOnFixedUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float fixedDeltaTime) =>
            ScriptBridge.InvokeFixedUpdate(U64(gcHandle), U64(entityBits), fixedDeltaTime);

        [JSExport]
        public static void BrowserOnLateUpdate([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits, float deltaTime) =>
            ScriptBridge.InvokeLateUpdate(U64(gcHandle), U64(entityBits), deltaTime);

        [JSExport]
        public static void BrowserOnDestroy([JSMarshalAs<JSType.BigInt>] long gcHandle, [JSMarshalAs<JSType.BigInt>] long entityBits) =>
            ScriptBridge.InvokeDestroy(U64(gcHandle), U64(entityBits));

        [JSExport]
        public static void BrowserOnCollision(
            [JSMarshalAs<JSType.BigInt>] long gcHandle,
            [JSMarshalAs<JSType.BigInt>] long entityBits,
            [JSMarshalAs<JSType.BigInt>] long otherEntityBits,
            int kind,
            int contactsPtr,
            int contactsLen,
            float totalImpulse) =>
            ScriptBridge.InvokeCollision(U64(gcHandle), U64(entityBits), U64(otherEntityBits), U8(kind), (nint)contactsPtr, contactsLen, totalImpulse);

        [JSExport]
        public static void BrowserOnTrigger(
            [JSMarshalAs<JSType.BigInt>] long gcHandle,
            [JSMarshalAs<JSType.BigInt>] long entityBits,
            [JSMarshalAs<JSType.BigInt>] long otherEntityBits,
            int kind) =>
            ScriptBridge.InvokeTrigger(U64(gcHandle), U64(entityBits), U64(otherEntityBits), U8(kind));

        [JSExport]
        public static void BrowserSyncToEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize) =>
            ScriptBridge.InvokeSyncToEcs(U64(gcHandle), (nint)blobPtr, U32(blobSize));

        [JSExport]
        public static void BrowserSyncFromEcs([JSMarshalAs<JSType.BigInt>] long gcHandle, int blobPtr, int blobSize) =>
            ScriptBridge.InvokeSyncFromEcs(U64(gcHandle), (nint)blobPtr, U32(blobSize));

        [JSExport]
        public static void BrowserSwapEvents() => ScriptBridge.InvokeSwapEvents();

        [JSExport]
        public static int BrowserPlayEnter(int bufPtr, int bufLen, int outBufPtrPtr, int outBufLenPtr) =>
            PlayModeRuntime.InvokeEnter((nint)bufPtr, bufLen, (nint)outBufPtrPtr, (nint)outBufLenPtr);

        [JSExport]
        public static void BrowserPlayExit() => PlayModeRuntime.InvokeExit();

        [JSExport]
        public static void BrowserPlayFree(int ptr) => PlayModeRuntime.InvokeFree((nint)ptr);

        [JSExport]
        public static int BrowserDataLoad(int assetIdPtr, int assetIdLen, [JSMarshalAs<JSType.BigInt>] long typeId, int tomlPtr, int tomlLen) =>
            DataBridge.InvokeLoadDataAsset((nint)assetIdPtr, assetIdLen, U64(typeId), (nint)tomlPtr, tomlLen);

        [JSExport]
        public static int BrowserDataEvict(int assetIdPtr, int assetIdLen) =>
            DataBridge.InvokeEvictDataAsset((nint)assetIdPtr, assetIdLen);

        [JSExport]
        public static int BrowserDataReload(int assetIdPtr, int assetIdLen, int tomlPtr, int tomlLen) =>
            DataBridge.InvokeReloadDataAsset((nint)assetIdPtr, assetIdLen, (nint)tomlPtr, tomlLen);

        private static ulong U64(long value) => unchecked((ulong)value);

        private static uint U32(int value) => unchecked((uint)value);

        private static byte U8(int value) => unchecked((byte)value);
    }
}
"#
}

fn write_dotnet_boot_config(output_dir: &Path, main_assembly_name: &str) -> Result<(), CliError> {
    let mut assemblies = Vec::new();
    let mut pdbs = Vec::new();
    let mut icu = Vec::new();
    let mut wasm_symbols = Vec::new();
    let mut has_native_wasm = false;
    let mut has_native_js = false;
    let mut has_runtime_js = false;
    let mut has_diagnostics_js = false;

    for entry in std::fs::read_dir(output_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        match name {
            "dotnet.native.wasm" => has_native_wasm = true,
            "dotnet.native.js" => has_native_js = true,
            "dotnet.runtime.js" => has_runtime_js = true,
            "dotnet.diagnostics.js" => has_diagnostics_js = true,
            _ => {
                if name.ends_with(".dll") {
                    assemblies.push(name.to_string());
                } else if name.ends_with(".pdb") {
                    pdbs.push(name.to_string());
                } else if name.ends_with(".dat") && name.starts_with("icudt") {
                    icu.push(name.to_string());
                } else if name == "dotnet.native.js.symbols" {
                    wasm_symbols.push(name.to_string());
                }
            }
        }
    }

    if !has_native_wasm || !has_native_js || !has_runtime_js {
        return Err(CliError::Other(format!(
            "browser-wasm publish output in {} is missing one or more required .NET runtime assets",
            output_dir.display()
        )));
    }

    assemblies.sort();
    pdbs.sort();
    icu.sort();
    wasm_symbols.sort();

    let mut config = String::new();
    config.push_str("// Auto-generated by acacia build. Do not edit.\n");
    config.push_str("export const config = {\n");
    config.push_str("  mainAssemblyName: ");
    config.push_str(&js_string_literal(main_assembly_name));
    config.push_str(",\n");
    config.push_str("  globalizationMode: \"invariant\",\n");
    config.push_str("  debugLevel: 0,\n");
    config.push_str("  resources: {\n");
    config.push_str("    wasmNative: [{ name: \"dotnet.native.wasm\" }],\n");
    config.push_str("    jsModuleNative: [{ name: \"dotnet.native.js\" }],\n");
    config.push_str("    jsModuleRuntime: [{ name: \"dotnet.runtime.js\" }],\n");
    if has_diagnostics_js {
        config.push_str("    jsModuleDiagnostics: [{ name: \"dotnet.diagnostics.js\" }],\n");
    }
    config.push_str("    assembly: ");
    push_resource_array(&mut config, &assemblies);
    config.push_str(",\n");
    config.push_str("    pdb: ");
    push_resource_array(&mut config, &pdbs);
    config.push_str(",\n");
    if !icu.is_empty() {
        config.push_str("    icu: ");
        push_resource_array(&mut config, &icu);
        config.push_str(",\n");
    }
    if !wasm_symbols.is_empty() {
        config.push_str("    wasmSymbols: ");
        push_resource_array(&mut config, &wasm_symbols);
        config.push_str(",\n");
    }
    config.push_str("  },\n");
    config.push_str("};\n");
    std::fs::write(output_dir.join("dotnet.boot.js"), config)?;
    Ok(())
}

fn write_web_managed_config(output_dir: &Path, assembly_name: &str) -> Result<(), CliError> {
    let mut config = String::new();
    config.push_str("// Auto-generated by acacia build. Do not edit.\n");
    config.push_str("export const mainAssemblyName = ");
    config.push_str(&js_string_literal(assembly_name));
    config.push_str(";\n");
    std::fs::write(output_dir.join("acacia_managed_config.js"), config)?;
    Ok(())
}

fn push_resource_array(out: &mut String, names: &[String]) {
    out.push('[');
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str("{ name: ");
        out.push_str(&js_string_literal(name));
        out.push_str(" }");
    }
    out.push(']');
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn xml_attribute_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Side-effect guard returned from [`inject_source_generator_targets`]. Wraps
/// the targets-file path so the caller can clean it up after `dotnet build`
/// runs, regardless of exit status.
struct InjectedTargets {
    path: Option<PathBuf>,
}

impl InjectedTargets {
    fn cleanup(self) -> std::io::Result<()> {
        if let Some(path) = self.path {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }
}

/// Write a temporary `Directory.Build.targets` next to the user's script
/// csproj that injects the Acacia source generator as an analyzer. This
/// matches what `Acacia.FieldScanner/TestFixtures.csproj` does explicitly
/// and unblocks user projects that only reference the engine.
/// Ensure the Roslyn analyzer DLL we reference from the AOT publish paths'
/// `Directory.Build.targets` is built and current. Both WASM AOT and Native
/// AOT use a prebuilt `<Analyzer Include="…dll" />` rather than a
/// `<ProjectReference>` because the ProjectReference graph trips
/// `PublishTrimmed=true` / `PublishAot=true` against the netstandard2.0
/// generator csproj (NETSDK1124 / NETSDK1207). That means the source generator
/// output ships only as fresh as the last manual build of the SourceGenerator
/// csproj. Run `dotnet build -c Release` once per build so edits to
/// `BehaviourRegistrationGenerator.cs` actually surface. The build is
/// incremental (~1s when up-to-date).
fn ensure_source_generator_dll() -> Result<(), CliError> {
    let csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("build")
        .arg(&csproj)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()
        .map_err(|err| {
            CliError::Other(format!(
                "failed to invoke `dotnet build` for the Acacia source generator: {err}"
            ))
        })?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Other(format!(
            "Acacia source generator build failed (exit {:?}).\nstdout:\n{}\nstderr:\n{}",
            output.status.code(),
            stdout,
            stderr,
        )));
    }
    Ok(())
}

///
/// If the user already supplied a `Directory.Build.targets`, leave it
/// alone -- their project knows what it's doing.
fn inject_source_generator_targets(csproj: &Path) -> Result<InjectedTargets, CliError> {
    inject_source_generator_targets_with_extra_compile(csproj, None, None)
}

fn inject_source_generator_targets_with_extra_compile(
    csproj: &Path,
    extra_compile: Option<&Path>,
    browser_engine_dll: Option<&Path>,
) -> Result<InjectedTargets, CliError> {
    let Some(scripts_dir) = csproj.parent() else {
        return Ok(InjectedTargets { path: None });
    };
    let targets_path = scripts_dir.join("Directory.Build.targets");
    if targets_path.exists() {
        if extra_compile.is_some() || browser_engine_dll.is_some() {
            return Err(CliError::Other(format!(
                "browser-wasm script build requires temporary Acacia MSBuild targets, but {} already exists",
                targets_path.display()
            )));
        }
        return Ok(InjectedTargets { path: None });
    }

    let generator_csproj =
        workspace_root().join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj");
    let generator_dll = workspace_root().join(
        "dotnet/Acacia/SourceGenerator/bin/Release/netstandard2.0/Acacia.SourceGenerator.dll",
    );
    let extra_compile_item = extra_compile
        .map(|path| {
            format!(
                r#"
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <Compile Include="{}" Link="AcaciaBrowserExports.g.cs" />
  </ItemGroup>"#,
                xml_attribute_escape(&path.display().to_string())
            )
        })
        .unwrap_or_default();
    let browser_engine_reference_item = browser_engine_dll
        .map(|path| {
            format!(
                r#"
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <Reference Remove="Acacia.Engine" />
    <Reference Include="Acacia.Engine">
      <HintPath>{}</HintPath>
    </Reference>
  </ItemGroup>"#,
                xml_attribute_escape(&path.display().to_string())
            )
        })
        .unwrap_or_default();

    // For the Native AOT publish we use a pre-built analyzer DLL (`<Analyzer>`)
    // rather than `<ProjectReference>`: PublishAot walks the project-reference
    // graph and chokes on the analyzer csproj's netstandard2.0 target framework
    // (NETSDK1124 / NETSDK1207). CoreCLR builds use the ProjectReference path so
    // the analyzer source-of-truth stays one csproj that MSBuild builds on
    // demand.
    let body = format!(
        r#"<Project>
  <!-- Auto-generated by acacia build. Removed at the end of the build. -->
  <PropertyGroup>
    <!-- The generated ScriptSync.g.cs uses `fixed` pointers; user csproj
         may omit AllowUnsafeBlocks, so enable it here. -->
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <!-- Marks this assembly as the game's leaf assembly. The Acacia source
         generator emits GeneratedRuntimeBootstrap (FFI surface) only in
         assemblies that set this. Acacia.Engine.csproj does not set it,
         so the engine library stops emitting duplicate FFI symbols. -->
    <AcaciaGameAssembly>true</AcaciaGameAssembly>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaGameAssembly" />
    <CompilerVisibleProperty Include="AcaciaBrowser" />
    <CompilerVisibleProperty Include="AcaciaWebBridgeC" />
  </ItemGroup>
  <PropertyGroup Condition="'$(AcaciaBrowser)' == 'true'">
    <DefineConstants>$(DefineConstants);ACACIA_BROWSER</DefineConstants>
  </PropertyGroup>
  <PropertyGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Native AOT publish: produce a shared library so the Rust host's
         dlsym(library, "acacia_managed_init") can find the entry point.
         Default OutputType for the user game csproj is Library; combined
         with NativeLib=Shared the AOT compiler emits libGameAssembly.dylib
         with [UnmanagedCallersOnly] methods as exported symbols. -->
    <NativeLib>Shared</NativeLib>
  </PropertyGroup>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true'">
    <!-- Without these, the trimmer drops [UnmanagedCallersOnly] methods in
         Acacia.Engine.dll (NativeEntry, DataBridge, etc.) because nothing
         in the user assembly statically references them — they bind via
         FFI at runtime. Rooting both assemblies keeps the entire FFI
         surface in the published dylib. -->
    <TrimmerRootAssembly Include="$(AssemblyName)" />
    <TrimmerRootAssembly Include="Acacia.Engine" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaBrowser)' == 'true' And '$(AcaciaWebBridgeC)' != ''">
    <NativeFileReference Include="$(AcaciaWebBridgeC)" />
  </ItemGroup>
{browser_engine_reference_item}
{extra_compile_item}
  <ItemGroup Condition="'$(AcaciaNativeAot)' != 'true' And '$(AcaciaBrowser)' != 'true'">
    <!-- Directory.Build.props registers the prebuilt generator for IDE use.
         Remove it from CoreCLR builds so the ProjectReference analyzer is not
         loaded alongside the prebuilt DLL. -->
    <Analyzer Remove="@(Analyzer-&gt;WithMetadataValue('Filename','Acacia.SourceGenerator'))" />
    <ProjectReference Include="{generator_csproj}"
                      OutputItemType="Analyzer"
                      ReferenceOutputAssembly="false" />
  </ItemGroup>
  <ItemGroup Condition="'$(AcaciaNativeAot)' == 'true' Or '$(AcaciaBrowser)' == 'true'">
    <Analyzer Remove="@(Analyzer-&gt;WithMetadataValue('Filename','Acacia.SourceGenerator'))" />
    <Analyzer Include="{generator_dll}" />
  </ItemGroup>
</Project>
"#,
        generator_csproj = generator_csproj.display(),
        generator_dll = generator_dll.display(),
        browser_engine_reference_item = browser_engine_reference_item,
        extra_compile_item = extra_compile_item,
    );

    std::fs::write(&targets_path, body)?;
    Ok(InjectedTargets {
        path: Some(targets_path),
    })
}

fn run_field_scanner_if_assembly_exists(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    run_field_scanner(csproj, output_dir, field_scan_output_dir, false)
}

fn run_field_scanner(
    csproj: &Path,
    output_dir: &Path,
    field_scan_output_dir: &Path,
    required: bool,
) -> Result<(), CliError> {
    let assembly_name = managed_assembly_name(csproj);
    let assembly = output_dir.join(format!("{assembly_name}.dll"));
    if !assembly.exists() {
        if required {
            return Err(CliError::Other(format!(
                "compiled script assembly {} was not found",
                assembly.display()
            )));
        }
        return Ok(());
    }

    std::fs::create_dir_all(field_scan_output_dir)?;
    let scanner_project = workspace_root().join("dotnet/Acacia/FieldScanner/FieldScanner.csproj");
    let output = std::process::Command::new("dotnet")
        .arg("run")
        .arg("--project")
        .arg(&scanner_project)
        .arg("--")
        .arg("--assembly")
        .arg(&assembly)
        .arg("--rust-output")
        .arg(field_scan_output_dir)
        .arg("--bin-output")
        .arg(output_dir)
        .output()
        .map_err(|e| CliError::Other(format!("failed to run Acacia.FieldScanner: {e}")))?;

    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    Err(CliError::Other(format!(
        "Acacia.FieldScanner failed: stdout: {}\nstderr: {}",
        stdout.trim(),
        stderr.trim()
    )))
}

/// Generate `field_map.bin` for a NativeAOT build.
///
/// The NativeAOT publish only emits the native shared library into
/// `output_dir`; the IL assembly that `Acacia.FieldScanner` reflects over lives
/// transiently in the project's redirected `obj` tree and never alongside its
/// `Acacia.Engine` dependency. Rather than guess the obj sub-path
/// (configuration/TFM/RID-dependent), do a lightweight CoreCLR `dotnet build`
/// of the same csproj into a temp directory — exactly what
/// `build_coreclr_project` does for the dev profile — which produces an IL
/// `GameAssembly.dll` next to `Acacia.Engine.dll`, then point the scanner at it
/// with `--bin-output` set to `output_dir` so `field_map.bin` lands where
/// `step_link` stages it.
fn generate_field_map_for_nativeaot(
    csproj: &Path,
    output_dir: &Path,
    il_build_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    generate_field_map_from_debug_il(csproj, output_dir, il_build_dir, field_scan_output_dir)
}

fn generate_field_map_from_debug_il(
    csproj: &Path,
    output_dir: &Path,
    il_build_dir: &Path,
    field_scan_output_dir: &Path,
) -> Result<(), CliError> {
    if il_build_dir.exists() {
        std::fs::remove_dir_all(il_build_dir)?;
    }
    std::fs::create_dir_all(il_build_dir)?;

    let injected_targets = inject_source_generator_targets(csproj)?;

    let build_status = std::process::Command::new("dotnet")
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg("Debug")
        .arg("-o")
        .arg(il_build_dir)
        .output();

    let _ = injected_targets.cleanup();

    let output =
        build_status.map_err(|e| CliError::Other(format!("failed to run dotnet build: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet build (field map IL) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner(csproj, il_build_dir, field_scan_output_dir, true)?;
    let generated = il_build_dir.join("field_map.bin");
    if !generated.exists() {
        return Err(CliError::Other(format!(
            "Acacia.FieldScanner did not produce {}",
            generated.display()
        )));
    }
    std::fs::copy(&generated, output_dir.join("field_map.bin"))?;
    Ok(())
}

fn managed_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn step_compile_runtime(ctx: &BuildContext) -> Result<PathBuf, CliError> {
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
        .arg("build")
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
    // W7: propagate the workspace-level `server` feature through to the
    // cargo invocation when `--headless` was passed on the CLI. The
    // feature gate cascades from `acacia-runtime/server` to
    // `acacia-net/server`, `acacia-window/server`, `acacia-render/server`,
    // etc., matching the ServerPlugins exclusion list in
    // the design notes. Client-only paths drop out via
    // `#[cfg(not(feature = "server"))]`.
    let mut features = Vec::new();
    if ctx.headless {
        features.push("server");
    }
    if ctx.target == TargetPlatform::Web {
        features.push("web");
    }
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

// Stages (copies) the runtime binary, scripts, and data into
// build/<target>/<profile>/linked/. Despite the name this performs no linking:
// the runtime was already linked by the cargo build in step_compile_runtime.
fn step_link(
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
        TargetPlatform::Linux | TargetPlatform::MacOS => {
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
        TargetPlatform::Ios => {
            let runtime = find_runtime_artifact(ctx.target, runtime_dir)?;
            let lib_path = output_dir.join("libacacia_runtime.a");
            std::fs::copy(runtime, &lib_path)?;
            eprintln!("  staged iOS static library: {}", lib_path.display());
        }
        TargetPlatform::Web => {
            let runtime = find_runtime_wasm_artifact(runtime_dir)?;
            let pkg_dir = output_dir.join("pkg");
            std::fs::create_dir_all(&pkg_dir)?;
            run_wasm_bindgen(&runtime, &pkg_dir)?;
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

fn run_wasm_bindgen(wasm_path: &Path, out_dir: &Path) -> Result<(), CliError> {
    let output = std::process::Command::new("wasm-bindgen")
        .arg("--target")
        .arg("web")
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--out-name")
        .arg("acacia_runtime")
        .arg(wasm_path)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run wasm-bindgen: {err}")))?;

    if output.status.success() {
        return Ok(());
    }

    Err(CliError::Other(format!(
        "wasm-bindgen failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    )))
}

fn step_bundle(ctx: &BuildContext, linked_dir: &Path) -> Result<PathBuf, CliError> {
    eprintln!("step 14/14: bundling for {}...", ctx.target.as_str());

    let output_dir = ctx.build_dir.join("bundle");
    std::fs::create_dir_all(&output_dir)?;

    let app_name = &ctx.manifest.project.name;

    let executable = match ctx.target {
        TargetPlatform::Windows => linked_dir.join(format!("{}.exe", app_name)),
        _ => linked_dir.join(app_name),
    };

    match ctx.target {
        TargetPlatform::MacOS => {
            crate::bundle::bundle_macos(&output_dir, app_name, &executable)?;
            eprintln!("  bundled macOS .app to {}", output_dir.display());
        }
        TargetPlatform::Windows => {
            crate::bundle::bundle_windows(&output_dir, app_name, &executable)?;
            eprintln!("  bundled Windows package to {}", output_dir.display());
        }
        TargetPlatform::Linux => {
            crate::bundle::bundle_linux(&output_dir, app_name, &executable)?;
            eprintln!("  bundled Linux package to {}", output_dir.display());
        }
        TargetPlatform::Android => {
            crate::bundle::bundle_android(&output_dir, app_name, linked_dir)?;
            eprintln!(
                "  bundled Android Gradle project to {}",
                output_dir.display()
            );
        }
        TargetPlatform::Ios => {
            crate::bundle::bundle_ios(&output_dir, app_name, linked_dir)?;
            eprintln!(
                "  bundled iOS Xcode-ready project to {}",
                output_dir.display()
            );
        }
        TargetPlatform::Web => {
            if output_dir.exists() {
                std::fs::remove_dir_all(&output_dir)?;
            }
            std::fs::create_dir_all(&output_dir)?;
            copy_payload_dir(&linked_dir.join("pkg"), &output_dir.join("pkg"))?;
            copy_payload_dir(&linked_dir.join("data"), &output_dir.join("data"))?;
            copy_payload_dir(&linked_dir.join("scripts"), &output_dir.join("scripts"))?;
            write_web_bundle_files(&output_dir, app_name)?;
            eprintln!("  bundled web app to {}", output_dir.display());
        }
    }

    Ok(output_dir)
}

fn write_web_bundle_files(output_dir: &Path, app_name: &str) -> Result<(), CliError> {
    let title = html_escape(app_name);
    let canvas_id = "acacia-canvas";
    let canvas_id_json = serde_json::to_string(canvas_id)
        .map_err(|err| CliError::Other(format!("failed to encode canvas id: {err}")))?;

    let index = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <style>
    html, body {{
      margin: 0;
      width: 100%;
      height: 100%;
      overflow: hidden;
      background: #0b0f14;
    }}
    canvas {{
      display: block;
      width: 100vw;
      height: 100vh;
      outline: none;
    }}
    pre#acacia-error {{
      position: fixed;
      inset: 16px;
      margin: 0;
      padding: 16px;
      overflow: auto;
      color: #ffd7d7;
      background: #2a1010;
      border: 1px solid #7c2d2d;
      font: 13px/1.4 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      white-space: pre-wrap;
    }}
  </style>
</head>
<body>
  <canvas id="{canvas_id}" tabindex="0"></canvas>
  <script type="module" src="./main.js"></script>
</body>
</html>
"#
    );

    let main = format!(
        r#"import init, {{ acacia_runtime_run_web }} from "./pkg/acacia_runtime.js";

const canvasId = {canvas_id_json};

try {{
  ensureWebGpuAvailable();
  installDefaultManagedBridge();
  const rust = await init();
  await installManagedScriptsIfPresent(rust);
  await acacia_runtime_run_web(canvasId, "data/", "scripts/");
}} catch (error) {{
  console.error(error);
  const pre = document.createElement("pre");
  pre.id = "acacia-error";
  pre.textContent = error instanceof Error ? error.stack ?? error.message : String(error);
  document.body.append(pre);
}}

function ensureWebGpuAvailable() {{
  if (!globalThis.navigator?.gpu) {{
    throw new Error("Acacia web target requires WebGPU (navigator.gpu). Use a browser/runtime with WebGPU enabled.");
  }}
}}

function installDefaultManagedBridge() {{
  globalThis.__acaciaManagedHasScripts = () => false;
  globalThis.__acaciaManagedInit = () => 0;
  globalThis.__acaciaManagedOnAwake = missingManagedCallback("OnAwake");
  globalThis.__acaciaManagedOnEnable = missingManagedCallback("OnEnable");
  globalThis.__acaciaManagedOnDisable = missingManagedCallback("OnDisable");
  globalThis.__acaciaManagedOnStart = missingManagedCallback("OnStart");
  globalThis.__acaciaManagedOnUpdate = missingManagedCallback("OnUpdate");
  globalThis.__acaciaManagedOnFixedUpdate = missingManagedCallback("OnFixedUpdate");
  globalThis.__acaciaManagedOnLateUpdate = missingManagedCallback("OnLateUpdate");
  globalThis.__acaciaManagedOnDestroy = missingManagedCallback("OnDestroy");
  globalThis.__acaciaManagedOnCollision = missingManagedCallback("OnCollision");
  globalThis.__acaciaManagedOnTrigger = missingManagedCallback("OnTrigger");
  globalThis.__acaciaManagedSyncFromEcs = missingManagedCallback("SyncFromEcs");
  globalThis.__acaciaManagedSyncToEcs = missingManagedCallback("SyncToEcs");
  globalThis.__acaciaManagedSwapEvents = missingManagedCallback("SwapEvents");
  globalThis.__acaciaManagedDataLoad = missingManagedCallback("DataLoad");
  globalThis.__acaciaManagedDataEvict = missingManagedCallback("DataEvict");
  globalThis.__acaciaManagedDataReload = missingManagedCallback("DataReload");
  globalThis.__acaciaManagedPlayEnter = missingManagedCallback("PlayEnter");
  globalThis.__acaciaManagedPlayExit = missingManagedCallback("PlayExit");
  globalThis.__acaciaManagedPlayFree = missingManagedCallback("PlayFree");
}}

function missingManagedCallback(name) {{
  return () => {{
    throw new Error(`Acacia managed callback ${{name}} was invoked before browser scripts were installed`);
  }};
}}

async function installManagedScriptsIfPresent(rust) {{
  let probe;
  try {{
    probe = await fetch("./scripts/dotnet.boot.js", {{ method: "HEAD", cache: "no-cache" }});
  }} catch (error) {{
    throw new Error(`failed to check Acacia managed browser bundle: ${{error}}`);
  }}
  if (probe.status === 404) {{
    return;
  }}
  if (!probe.ok) {{
    throw new Error(`failed to check Acacia managed browser bundle: HTTP ${{probe.status}}`);
  }}

  const [dotnetModule, bridgeModule, managedConfig] = await Promise.all([
    import("./scripts/dotnet.js"),
    import("./scripts/acacia_web_bridge.js"),
    import("./scripts/acacia_managed_config.js"),
  ]);
  bridgeModule.installAcaciaWebBridge(rust);
  const dotnetApi = await dotnetModule.dotnet
    .withConfigSrc("./dotnet.boot.js")
    .withMainAssembly(managedConfig.mainAssemblyName)
    .create();
  const exportsRoot = await dotnetApi.getAssemblyExports(managedConfig.mainAssemblyName);
  bridgeModule.installAcaciaManagedBridge(dotnetApi, exportsRoot, rust);
}}
"#
    );

    std::fs::write(output_dir.join("index.html"), index)?;
    std::fs::write(output_dir.join("main.js"), main)?;
    Ok(())
}

fn html_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn runtime_cargo_target_args(target: TargetPlatform) -> Vec<&'static str> {
    if target.is_mobile() {
        // Mobile targets need the cdylib/staticlib for JNI/Frameworks linkage.
        vec!["--lib"]
    } else if target == TargetPlatform::Web {
        vec!["--lib"]
    } else {
        vec!["--bin", "acacia-runtime"]
    }
}

fn configure_runtime_build_env(
    target: TargetPlatform,
    command: &mut std::process::Command,
) -> Result<(), CliError> {
    if target != TargetPlatform::Android {
        return Ok(());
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
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        if let Some(path) = versions.pop() {
            return Some(path);
        }
    }

    None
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
        TargetPlatform::Linux | TargetPlatform::MacOS => "acacia-runtime",
        TargetPlatform::Android => "libacacia_runtime.so",
        TargetPlatform::Ios => "libacacia_runtime.a",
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

fn copy_payload_dir(src: &Path, dst: &Path) -> Result<(), CliError> {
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
fn prune_non_runtime_script_artifacts(scripts_dir: &Path) -> Result<(), CliError> {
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

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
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

fn find_csproj(dir: &Path) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("csproj") {
            return Some(path);
        }
    }
    None
}

fn walk_files(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    walk_files_inner(dir, &mut files)?;
    Ok(files)
}

fn walk_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_loader::Catalog;
    use std::str::FromStr;

    #[test]
    fn build_context_construction() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test-game"

[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        assert_eq!(ctx.manifest.project.name, "test-game");
        assert_eq!(
            ctx.build_dir,
            project_dir.join("build/x86_64-unknown-linux-gnu/dev")
        );
        assert_eq!(ctx.cache_dir, project_dir.join(".acacia-cache"));
        assert_eq!(ctx.asset_dir, project_dir.join("assets"));
    }

    #[test]
    fn empty_import_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_import(&ctx).unwrap();
    }

    #[test]
    fn import_preserves_preassigned_asset_ids() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(
            0x11111111_2222_3333_4444_555555555555,
        ));

        std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
        std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
        std::fs::write(
            project_dir.join("assets.registry"),
            format!(
                r#"
[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
type_name = "TextAsset"
"#
            ),
        )
        .unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_import(&ctx).unwrap();

        // Step 1 keys the cache directory by platform profile: the default
        // profile name is `"desktop"`.
        assert!(ctx
            .cache_dir
            .join("desktop")
            .join(format!("{fixed_id}.bin"))
            .exists());
        let registry_source = std::fs::read_to_string(project_dir.join("assets.registry")).unwrap();
        let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();
        assert!(registry.lookup(fixed_id).is_some());
    }

    #[test]
    fn cache_file_index_prefers_target_profile_over_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().join(".acacia-cache");
        let id = AssetId::new();

        std::fs::create_dir_all(cache_dir.join("web")).unwrap();
        std::fs::create_dir_all(cache_dir.join("desktop")).unwrap();
        let web_path = cache_dir.join("web").join(format!("{id}.tex"));
        let desktop_path = cache_dir.join("desktop").join(format!("{id}.bin"));
        std::fs::write(&web_path, b"web").unwrap();
        std::fs::write(&desktop_path, b"desktop").unwrap();

        let index = CacheFileIndex::build(&cache_dir, "web").unwrap();
        assert_eq!(index.lookup(id).as_deref(), Some(web_path.as_path()));
    }

    #[test]
    fn build_step_generates_project_audio_buses() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("ProjectSettings")).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/scripts")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();
        std::fs::write(
            project_dir.join("ProjectSettings/audio_mixer.toml"),
            r#"
[[buses]]
name = "Master"
id = 0

[[buses]]
name = "Music"
id = 1
parent = "Master"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_generate_project_audio_buses(&ctx).unwrap();

        let generated =
            std::fs::read_to_string(project_dir.join("assets/scripts/ProjectAudioBuses.g.cs"))
                .unwrap();
        assert!(generated.contains("namespace TestGame.Scripts;"));
        assert!(generated.contains("public static AudioBusId Music => new(1u);"));
    }

    #[test]
    fn audio_core_sample_registry_and_scene_refs_are_valid() {
        let repo_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap();
        let sample_dir = repo_dir.join("samples/audio-core");
        let registry_path = sample_dir.join("assets.registry");
        let registry_source = std::fs::read_to_string(&registry_path).unwrap();
        let registry = acacia_asset::AssetRegistry::from_toml(&registry_source).unwrap();

        for entry in registry.all_entries() {
            let asset_path = sample_dir.join("assets").join(&entry.path);
            assert!(
                asset_path.exists(),
                "missing sample asset {} for {}",
                asset_path.display(),
                entry.id
            );
        }

        let scenes_dir = sample_dir.join("Scenes");
        for scene_path in walk_files(&scenes_dir).unwrap() {
            if scene_path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let source = std::fs::read_to_string(&scene_path).unwrap();
            let value = toml::from_str::<toml::Value>(&source).unwrap();
            let mut refs = Vec::new();
            collect_asset_ids_from_toml(&value, &mut refs);
            assert!(
                !refs.is_empty(),
                "sample scene {} should reference registered assets",
                scene_path.display()
            );
            for asset_id in refs {
                assert!(
                    registry.lookup(asset_id).is_some(),
                    "sample scene {} references unregistered asset {}",
                    scene_path.display(),
                    asset_id
                );
            }
        }
    }

    fn collect_asset_ids_from_toml(value: &toml::Value, out: &mut Vec<AssetId>) {
        match value {
            toml::Value::String(value) => {
                if let Ok(id) = AssetId::from_str(value) {
                    out.push(id);
                }
            }
            toml::Value::Array(values) => {
                for value in values {
                    collect_asset_ids_from_toml(value, out);
                }
            }
            toml::Value::Table(values) => {
                for (key, value) in values {
                    // `id`/`parent` carry node-identity UUIDs, not asset refs.
                    if key == "id" || key == "parent" {
                        continue;
                    }
                    collect_asset_ids_from_toml(value, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn pack_complex_tree_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let tree_toml = r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "complex-tree"
format_version = 1

[node_file.settings]
ambient_color = [0.2, 0.2, 0.3]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "environment"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "player"
order = 1
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [5.0, 0.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshRenderer3D]
mesh = "assets://meshes/character.glb"
material = "assets://materials/default.material"

[node.components.Rigidbody3D]
mass = 80.0
use_gravity = true

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "enemy-instance"
order = 2
instance = "assets://scenes/prefabs/enemy_grunt.acacia"

[node.transform_3d]
position = [10.0, 0.0, -5.0]
rotation = [0.0, 0.7071, 0.0, 0.7071]
scale = [1.0, 1.0, 1.0]

[node.overrides.components.Health]
max_hp = 50
"#;
        std::fs::write(project_dir.join("assets/scenes/complex.acacia"), tree_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_nodes(&ctx).unwrap();

        let bin_path = ctx.build_dir.join("data/scenes/complex.bin");
        assert!(bin_path.exists());

        let bin_data = std::fs::read(&bin_path).unwrap();
        let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
        assert_eq!(roundtrip.header.name, "complex-tree");
        assert_eq!(roundtrip.header.settings.ambient_color, [0.2, 0.2, 0.3]);
        assert_eq!(roundtrip.nodes.len(), 3);

        assert_eq!(roundtrip.nodes[0].name, "environment");
        assert!(roundtrip.nodes[0].parent.is_none());

        assert_eq!(roundtrip.nodes[1].name, "player");
        assert!(roundtrip.nodes[1].parent.is_some());
        assert!(roundtrip.nodes[1].components.contains_key("MeshRenderer3D"));
        assert!(roundtrip.nodes[1].components.contains_key("Rigidbody3D"));

        assert_eq!(roundtrip.nodes[2].name, "enemy-instance");
        assert_eq!(
            roundtrip.nodes[2].instance.as_deref(),
            Some("assets://scenes/prefabs/enemy_grunt.acacia")
        );
        assert!(roundtrip.nodes[2].overrides.is_some());
    }

    #[test]
    fn pack_2d_tree_round_trip_as_acnd() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let tree_toml = r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "two-d-tree"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "camera"
order = 0

[node.transform_2d]
position = [10.0, 20.0]
rotation = 0.25
scale = [1.0, 1.0]
"#;
        std::fs::write(project_dir.join("assets/scenes/main.acacia"), tree_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_nodes(&ctx).unwrap();

        let bin_path = ctx.build_dir.join("data/scenes/main.bin");
        let bin_data = std::fs::read(&bin_path).unwrap();
        assert_eq!(&bin_data[0..4], b"ACND");
        let roundtrip = acacia_node::binary::read_binary(&bin_data).unwrap();
        let transform_2d = roundtrip.nodes[0]
            .transform_2d
            .as_ref()
            .expect("2D transform should be preserved in binary");
        assert_eq!(transform_2d.position, [10.0, 20.0]);
        assert_eq!(transform_2d.rotation, 0.25);
    }

    #[test]
    fn pack_tree_rejects_conflicting_transform_tables() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let tree_toml = r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "bad-tree"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "bad"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
        std::fs::write(project_dir.join("assets/scenes/main.acacia"), tree_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let error = step_pack_nodes(&ctx).expect_err("conflicting transforms should fail packing");
        assert!(
            error
                .to_string()
                .contains("both [node.transform_3d] and [node.transform_2d]"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn runtime_manifest_points_to_packed_startup_node() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::create_dir_all(project_dir.join("assets/scenes/levels")).unwrap();
        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
[build]
startup_scene = "assets/scenes/levels/start.acacia"
"#,
        )
        .unwrap();
        std::fs::write(
            project_dir.join("assets/scenes/levels/start.acacia"),
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "start"
format_version = 1
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::MacOS).unwrap();
        step_pack_nodes(&ctx).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        assert!(ctx.build_dir.join("data/scenes/levels/start.bin").exists());
        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(
            manifest.startup_node_bin.as_deref(),
            Some("scenes/levels/start.bin")
        );
        assert_eq!(manifest.max_save_slots, 10);
        assert_eq!(manifest.persistence_encryption, "none");
        assert_eq!(manifest.persistence_integrity, "none");
        assert_eq!(manifest.persistence_secret_key_env, None);
    }

    #[test]
    fn runtime_manifest_serialises_isometric_angle_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "iso-game"
[engine]
version = "0.1.0"
[rendering_2d]
isometric_angle = 30.0

[persistence]
max_save_slots = 7
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        assert!(
            manifest_text.contains("isometric_angle"),
            "runtime.toml should contain isometric_angle when set"
        );
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.isometric_angle, Some(30.0));
        assert_eq!(manifest.max_save_slots, 7);
        assert_eq!(manifest.persistence_encryption, "none");
        assert_eq!(manifest.persistence_integrity, "none");
    }

    #[test]
    fn runtime_manifest_omits_isometric_angle_when_not_set() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "plain-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        assert!(
            !manifest_text.contains("isometric_angle"),
            "runtime.toml should NOT contain isometric_angle when not set"
        );
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.isometric_angle, None);
    }

    #[test]
    fn runtime_manifest_serialises_persistence_protection() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "protected-game"
[engine]
version = "0.1.0"

[persistence]
max_save_slots = 5
encryption = "aes_256_gcm"
integrity = "hmac_sha256"
secret_key_env = "ACACIA_SAVE_KEY"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_write_runtime_manifest(&ctx).unwrap();

        let manifest_text = std::fs::read_to_string(ctx.build_dir.join("data/runtime.toml"))
            .expect("runtime manifest should exist");
        let manifest: RuntimeManifest = toml::from_str(&manifest_text).unwrap();
        assert_eq!(manifest.max_save_slots, 5);
        assert_eq!(manifest.persistence_encryption, "aes-256-gcm");
        assert_eq!(manifest.persistence_integrity, "hmac-sha256");
        assert_eq!(
            manifest.persistence_secret_key_env.as_deref(),
            Some("ACACIA_SAVE_KEY")
        );
    }

    #[test]
    fn runtime_manifest_rejects_unknown_persistence_protection() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "bad-protection-game"
[engine]
version = "0.1.0"

[persistence]
encryption = "rot13"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_write_runtime_manifest(&ctx).unwrap_err();
        assert!(err.to_string().contains("unknown persistence encryption"));
    }

    #[test]
    fn runtime_manifest_rejects_protection_without_secret_env() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "missing-secret-game"
[engine]
version = "0.1.0"

[persistence]
integrity = "hmac-sha256"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_write_runtime_manifest(&ctx).unwrap_err();
        assert!(err.to_string().contains("requires secret_key_env"));
    }

    #[test]
    fn missing_csharp_project_still_creates_scripts_dir() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let scripts_dir = step_compile_csharp(&ctx).unwrap();
        assert!(scripts_dir.exists());
    }

    #[test]
    fn missing_manifest_fails() {
        let dir = tempfile::tempdir().unwrap();
        let result = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux);
        assert!(result.is_err());
    }

    #[test]
    fn step4_compile_runtime_uses_expected_cargo_targets() {
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Linux),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Windows),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::MacOS),
            vec!["--bin", "acacia-runtime"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Android),
            vec!["--lib"]
        );
        assert_eq!(
            runtime_cargo_target_args(TargetPlatform::Ios),
            vec!["--lib"]
        );
    }

    #[test]
    fn step4_compile_runtime_artifact_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(dir.path(), BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let runtime_base = ctx.build_dir.join("runtime");
        let expected_artifact = runtime_base.join("x86_64-unknown-linux-gnu").join("debug");
        assert_eq!(
            expected_artifact,
            runtime_base.join(ctx.target.rust_target()).join("debug"),
        );

        let ctx =
            BuildContext::new(dir.path(), BuildProfile::Release, TargetPlatform::MacOS).unwrap();
        let runtime_base = ctx.build_dir.join("runtime");
        let expected_artifact = runtime_base.join("aarch64-apple-darwin").join("release");
        assert_eq!(
            expected_artifact,
            runtime_base.join(ctx.target.rust_target()).join("release"),
        );
    }

    #[test]
    fn step5_link_android_stages_native_library() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
        let runtime_dir = ctx.build_dir.join("runtime");
        let scripts_dir = ctx.build_dir.join("scripts-native");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::create_dir_all(ctx.build_dir.join("data")).unwrap();
        std::fs::write(runtime_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();
        std::fs::write(ctx.build_dir.join("data/catalog.bin"), "fake-catalog").unwrap();

        let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
        assert!(linked_dir.join("libacacia_runtime.so").exists());
        assert!(linked_dir.join("data/catalog.bin").exists());
    }

    #[test]
    fn step5_link_ios_stages_static_library() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
        let runtime_dir = ctx.build_dir.join("runtime");
        let scripts_dir = ctx.build_dir.join("scripts-native");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(runtime_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

        let linked_dir = step_link(&ctx, &runtime_dir, &scripts_dir).unwrap();
        assert!(linked_dir.join("libacacia_runtime.a").exists());
    }

    #[test]
    fn prune_drops_source_generator_artifacts_and_keeps_entry_assembly() {
        let dir = tempfile::tempdir().unwrap();
        let scripts_dir = dir.path();

        // Files the source generator emits as part of its netstandard2.0
        // build (analyzer payload + a stray runtimeconfig from its
        // host project) — these must all be pruned.
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.pdb"), "fake").unwrap();
        std::fs::write(scripts_dir.join("Acacia.SourceGenerator.deps.json"), "fake").unwrap();
        std::fs::write(
            scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.json"),
            "fake",
        )
        .unwrap();
        std::fs::write(
            scripts_dir.join("Acacia.SourceGenerator.runtimeconfig.dev.json"),
            "fake",
        )
        .unwrap();

        // Engine + game-assembly payload — kept.
        std::fs::write(scripts_dir.join("Acacia.Engine.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("GameAssembly.dll"), "fake").unwrap();
        std::fs::write(scripts_dir.join("GameAssembly.runtimeconfig.json"), "fake").unwrap();
        // Unrelated assembly that happens to share the SourceGenerator
        // prefix without a trailing dot — must NOT be pruned.
        std::fs::write(
            scripts_dir.join("Acacia.SourceGeneratorRuntime.dll"),
            "fake",
        )
        .unwrap();

        prune_non_runtime_script_artifacts(scripts_dir).unwrap();

        assert!(!scripts_dir.join("Acacia.SourceGenerator.dll").exists());
        assert!(!scripts_dir.join("Acacia.SourceGenerator.pdb").exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.deps.json")
            .exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.runtimeconfig.json")
            .exists());
        assert!(!scripts_dir
            .join("Acacia.SourceGenerator.runtimeconfig.dev.json")
            .exists());

        assert!(scripts_dir.join("Acacia.Engine.dll").exists());
        assert!(scripts_dir.join("GameAssembly.dll").exists());
        assert!(scripts_dir.join("GameAssembly.runtimeconfig.json").exists());
        assert!(scripts_dir
            .join("Acacia.SourceGeneratorRuntime.dll")
            .exists());
    }

    #[test]
    fn step6_bundle_macos_creates_app_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::MacOS).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.exists());
        assert!(bundle_dir
            .join("my-game.app/Contents/MacOS/my-game")
            .exists());
        assert!(bundle_dir.join("my-game.app/Contents/Info.plist").exists());
    }

    #[test]
    fn step6_bundle_linux_creates_launch_script() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("my-game"), "fake-executable").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.join("my-game/my-game").exists());
        assert!(bundle_dir.join("my-game/launch.sh").exists());
    }

    #[test]
    fn step6_bundle_android_creates_gradle_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Android).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("libacacia_runtime.so"), "fake-runtime").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir.join("my-game-android/settings.gradle").exists());
        assert!(bundle_dir
            .join("my-game-android/app/src/main/AndroidManifest.xml")
            .exists());
        assert!(bundle_dir
            .join("my-game-android/app/src/main/jniLibs/arm64-v8a/libacacia_runtime.so")
            .exists());
    }

    #[test]
    fn step6_bundle_ios_creates_xcode_ready_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "my-game"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Ios).unwrap();
        let linked_dir = ctx.build_dir.join("linked");
        std::fs::create_dir_all(&linked_dir).unwrap();
        std::fs::write(linked_dir.join("libacacia_runtime.a"), "fake-runtime").unwrap();

        let bundle_dir = step_bundle(&ctx, &linked_dir).unwrap();
        assert!(bundle_dir
            .join("my-game-ios/Libraries/libacacia_runtime.a")
            .exists());
        assert!(bundle_dir.join("my-game-ios/Sources/main.m").exists());
        assert!(bundle_dir.join("my-game-ios/App/Info.plist").exists());
        assert!(bundle_dir
            .join("my-game-ios/my-game.xcodeproj/project.pbxproj")
            .exists());
    }

    fn write_registry_toml(entries: &[(AssetId, &str)]) -> String {
        let mut s = String::new();
        for (id, path) in entries {
            s.push_str(&format!("[[assets]]\nid = \"{id}\"\npath = \"{path}\"\n\n",));
        }
        s
    }

    #[test]
    fn pack_content_groups_writes_group_files() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_a = AssetId::new();
        let id_b = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
ui = ["{id_a}"]
common = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"asset-a-data").unwrap();
        std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"asset-b-data").unwrap();

        let registry_toml =
            write_registry_toml(&[(id_a, "textures/ui_button.png"), (id_b, "audio/click.wav")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();

        let group_file = ctx.build_dir.join("data/groups/core.group");
        assert!(group_file.exists(), "group file should exist");

        let group_data = std::fs::read(&group_file).unwrap();
        assert_eq!(&group_data[..4], b"AGRP", "magic bytes should be AGRP");

        let version = u32::from_le_bytes(group_data[4..8].try_into().unwrap());
        assert_eq!(version, 1, "version should be 1");

        let asset_count = u32::from_le_bytes(group_data[8..12].try_into().unwrap());
        assert_eq!(asset_count, 2, "should contain 2 assets");

        let compression_byte = group_data[12];
        assert_eq!(compression_byte, 1, "compression byte 1 = lz4");
    }

    #[test]
    fn pack_content_groups_default_group_for_unassigned() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_assigned = AssetId::new();
        let id_unassigned = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
core_label = ["{id_assigned}"]

[assets.content_groups.core]
labels = ["core_label"]
always_loaded = true
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_assigned}.bin")), b"assigned").unwrap();
        std::fs::write(
            cache_dir.join(format!("{id_unassigned}.bin")),
            b"unassigned",
        )
        .unwrap();

        let registry_toml = write_registry_toml(&[
            (id_assigned, "meshes/hero.glb"),
            (id_unassigned, "textures/grass.png"),
        ]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();

        assert!(
            ctx.build_dir.join("data/groups/core.group").exists(),
            "core group should exist"
        );
        assert!(
            ctx.build_dir.join("data/groups/default.group").exists(),
            "default group should exist for unassigned assets"
        );
    }

    #[test]
    fn generate_catalog_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id_a = AssetId::new();
        let id_b = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
ui = ["{id_a}", "{id_b}"]

[assets.content_groups.core]
labels = ["ui"]
always_loaded = true
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id_a}.bin")), b"data-a-contents").unwrap();
        std::fs::write(cache_dir.join(format!("{id_b}.bin")), b"data-b-contents").unwrap();

        let registry_toml =
            write_registry_toml(&[(id_a, "textures/button.png"), (id_b, "audio/click.wav")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let catalog_path = ctx.build_dir.join("data/catalog.bin");
        assert!(catalog_path.exists(), "catalog.bin should exist");

        let catalog_bytes = std::fs::read(&catalog_path).unwrap();
        let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("should parse catalog");

        let entry_a = catalog.resolve_id(id_a).expect("should find asset A");
        assert_eq!(entry_a.type_name, "Texture");
        assert_eq!(entry_a.keys, vec!["textures/button.png"]);
        assert!(entry_a.labels.contains(&"ui".to_string()));

        let entry_b = catalog.resolve_id(id_b).expect("should find asset B");
        assert_eq!(entry_b.type_name, "AudioClip");
        assert_eq!(entry_b.keys, vec!["audio/click.wav"]);

        let toml_path = ctx.build_dir.join("data/catalog.toml");
        assert!(
            toml_path.exists(),
            "catalog.toml should exist for Dev builds"
        );
    }

    #[test]
    fn generate_catalog_no_toml_in_release() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

        let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        assert!(ctx.build_dir.join("data/catalog.bin").exists());
        assert!(
            !ctx.build_dir.join("data/catalog.toml").exists(),
            "catalog.toml should NOT exist for Release builds"
        );
    }

    /// Release builds must emit a `catalog.bin` whose group descriptors list
    /// the on-disk `.group` files, because the web loader fetches the group
    /// blobs by reading those filenames out of `catalog.bin`. If this
    /// regresses (e.g. groups disappear from `catalog.bin` in release, or the
    /// release catalog stops being emitted at all), the browser loader boots
    /// with no playable content.
    #[test]
    fn generate_catalog_release_bin_lists_group_files() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let id = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
all = ["{id}"]

[assets.content_groups.main]
labels = ["all"]
compression = ""
"#,
            ),
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

        let registry_toml = write_registry_toml(&[(id, "models/hero.glb")]);
        std::fs::write(project_dir.join("assets.registry"), registry_toml).unwrap();

        let ctx =
            BuildContext::new(project_dir, BuildProfile::Release, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let catalog_path = ctx.build_dir.join("data/catalog.bin");
        let catalog_bytes = std::fs::read(&catalog_path).expect("catalog.bin should exist");
        let catalog = BinaryCatalog::from_bytes(&catalog_bytes).expect("catalog.bin should decode");

        let entry = catalog.resolve_id(id).expect("asset should be cataloged");
        let group = catalog
            .group_descriptor(entry.content_group)
            .expect("group descriptor should be present");
        assert!(
            group.file.ends_with(".group"),
            "group file should be a .group blob, got {:?}",
            group.file
        );
        assert!(
            ctx.build_dir.join("data").join(&group.file).exists(),
            "group blob {} should exist on disk for the loader to fetch",
            group.file
        );
    }

    #[test]
    fn pack_content_groups_empty_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();

        std::fs::create_dir_all(project_dir.join("assets")).unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        step_pack_content_groups(&ctx).unwrap();
        step_generate_catalog(&ctx).unwrap();

        let staging_path = ctx.build_dir.join("data/.catalog_staging/staging.toml");
        assert!(
            !staging_path.exists(),
            "staging should be cleaned up after catalog generation"
        );
    }

    #[test]
    fn type_name_from_path_covers_extensions() {
        assert_eq!(type_name_from_path("hero.png"), "Texture");
        assert_eq!(type_name_from_path("hero.jpg"), "Texture");
        assert_eq!(type_name_from_path("hero.webp"), "Texture");
        assert_eq!(type_name_from_path("hero.tiff"), "Texture");
        assert_eq!(type_name_from_path("hero.glb"), "Mesh");
        assert_eq!(type_name_from_path("hero.fbx"), "Mesh");
        assert_eq!(type_name_from_path("click.wav"), "AudioClip");
        assert_eq!(type_name_from_path("click.ogg"), "AudioClip");
        assert_eq!(type_name_from_path("face.acmorph"), "MorphTargetData");
        assert_eq!(type_name_from_path("main.acacia"), "Node");
        assert_eq!(type_name_from_path("data.json"), "TextAsset");
        assert_eq!(type_name_from_path("project.acaciadata"), "BinaryAsset");
        assert_eq!(type_name_from_path("unknown.xyz"), "BinaryAsset");
    }

    #[test]
    fn acaciadata_type_name_from_registry_or_header() {
        use std::path::Path;

        // No explicit type_name and no readable header -> error.
        let err = type_name_for_registry_entry(
            "project.acaciadata",
            None,
            Path::new("/nonexistent.acaciadata"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("type_name"), "error: {err}");

        // An explicit registry type_name wins (no file read needed).
        assert_eq!(
            type_name_for_registry_entry(
                "project.acaciadata",
                Some("RenderSettings"),
                Path::new("/x")
            )
            .unwrap(),
            "RenderSettings"
        );

        // With no explicit type_name, derive it from the `.acaciadata` header
        // (the source of truth) rather than failing the build.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("renderer.acaciadata");
        std::fs::write(&file, "type = \"AcaciaRendererAsset\"\nx = 1\n").unwrap();
        assert_eq!(
            type_name_for_registry_entry("assets/renderer.acaciadata", None, &file).unwrap(),
            "AcaciaRendererAsset"
        );
    }

    #[test]
    fn parse_compression_variants() {
        assert_eq!(parse_compression("core", "lz4").unwrap(), Compression::Lz4);
        assert_eq!(parse_compression("core", "LZ4").unwrap(), Compression::Lz4);
        assert_eq!(
            parse_compression("core", "zstd").unwrap(),
            Compression::Zstd
        );
        assert_eq!(
            parse_compression("core", "Zstd").unwrap(),
            Compression::Zstd
        );
        assert_eq!(
            parse_compression("core", "none").unwrap(),
            Compression::None
        );
        assert_eq!(parse_compression("core", "").unwrap(), Compression::Lz4);
        assert!(parse_compression("core", "invalid").is_err());
    }

    #[test]
    fn pack_content_groups_rejects_invalid_compression() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.content_groups.core]
labels = []
compression = "brotli"
"#,
        )
        .unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
        assert!(err.contains("invalid compression"), "error: {err}");
    }

    #[test]
    fn pack_content_groups_rejects_labeled_asset_missing_registry_entry() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let id = AssetId::new();

        std::fs::write(
            project_dir.join("acacia.toml"),
            format!(
                r#"
[project]
name = "test"
[engine]
version = "0.1.0"

[assets.labels]
core = ["{id}"]

[assets.content_groups.core]
labels = ["core"]
compression = "lz4"
"#
            ),
        )
        .unwrap();
        let cache_dir = project_dir.join(".acacia-cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(cache_dir.join(format!("{id}.bin")), b"data").unwrap();

        let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        let err = step_pack_content_groups(&ctx).unwrap_err().to_string();
        assert!(err.contains("assets.registry"), "error: {err}");
    }

    #[test]
    fn merge_package_assets_rejects_exported_assets_without_registry() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path().join("project");
        let package_dir = dir.path().join("pixel-fx");
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::create_dir_all(&package_dir).unwrap();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"
[engine]
version = "0.1.0"
"#,
        )
        .unwrap();
        std::fs::write(
            package_dir.join("package.toml"),
            r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
assets = ["assets/**"]
"#,
        )
        .unwrap();

        let mut ctx =
            BuildContext::new(&project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap();
        ctx.package_dirs
            .push(("pixel-fx".to_string(), package_dir.clone()));

        let err = step_merge_package_assets(&ctx).unwrap_err().to_string();
        assert!(err.contains("assets.registry"), "error: {err}");
    }

    #[test]
    fn native_plugin_filenames_are_target_aware() {
        assert_eq!(
            dylib_filename_for_target("my-plugin", TargetPlatform::Windows),
            "my_plugin.dll"
        );
        assert_eq!(
            dylib_filename_for_target("my-plugin", TargetPlatform::MacOS),
            "libmy_plugin.dylib"
        );
        assert_eq!(
            dylib_filename_for_target("my-plugin", TargetPlatform::Linux),
            "libmy_plugin.so"
        );
        assert_eq!(
            dylib_filename_for_target("my-plugin", TargetPlatform::Android),
            "libmy_plugin.so"
        );
        assert_eq!(
            staticlib_filename_for_target("my-plugin", TargetPlatform::Windows),
            "my_plugin.lib"
        );
        assert_eq!(
            staticlib_filename_for_target("my-plugin", TargetPlatform::Linux),
            "libmy_plugin.a"
        );
    }

    #[test]
    fn native_plugin_artifact_paths_include_target_triple() {
        let crate_dir = PathBuf::from("/project/plugins/my-plugin");

        assert_eq!(
            native_plugin_dylib_output_path(
                &crate_dir,
                "my-plugin",
                TargetPlatform::Linux,
                "debug"
            ),
            crate_dir
                .join("target")
                .join("x86_64-unknown-linux-gnu")
                .join("debug")
                .join("libmy_plugin.so")
        );
        assert_eq!(
            native_plugin_dylib_output_path(
                &crate_dir,
                "my-plugin",
                TargetPlatform::Windows,
                "release"
            ),
            crate_dir
                .join("target")
                .join("x86_64-pc-windows-msvc")
                .join("release")
                .join("my_plugin.dll")
        );
        assert_eq!(
            native_plugin_staticlib_output_path(&crate_dir, "my-plugin", TargetPlatform::MacOS),
            crate_dir
                .join("target")
                .join("aarch64-apple-darwin")
                .join("release")
                .join("libmy_plugin.a")
        );
    }

    fn runtime_manifest_with_native_plugins(
        native_plugins: std::collections::HashMap<String, String>,
    ) -> RuntimeManifest {
        RuntimeManifest {
            project_name: "plugin-game".to_string(),
            startup_scene: None,
            startup_node_bin: None,
            max_save_slots: 1,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            plugins: Vec::new(),
            project_settings: Vec::new(),
            isometric_angle: None,
            static_native_plugins: Vec::new(),
            native_plugins,
        }
    }

    #[test]
    fn runtime_manifest_serialises_static_native_plugins() {
        let mut manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());
        manifest.static_native_plugins = vec!["pathfinding".to_string(), "physics".to_string()];

        let toml = toml::to_string_pretty(&manifest).unwrap();
        assert!(
            toml.contains("static_native_plugins = [")
                && toml.contains("\"pathfinding\"")
                && toml.contains("\"physics\""),
            "runtime.toml should list static_native_plugins, got:\n{toml}"
        );

        let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
        assert_eq!(
            round_tripped.static_native_plugins,
            vec!["pathfinding".to_string(), "physics".to_string()]
        );
    }

    #[test]
    fn runtime_manifest_omits_empty_static_native_plugins() {
        let manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());

        let toml = toml::to_string_pretty(&manifest).unwrap();
        assert!(
            !toml.contains("static_native_plugins"),
            "empty static_native_plugins should be skipped, got:\n{toml}"
        );

        let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
        assert!(round_tripped.static_native_plugins.is_empty());
    }

    #[test]
    fn runtime_manifest_serialises_native_plugins_table() {
        let mut native_plugins = std::collections::HashMap::new();
        native_plugins.insert(
            "pathfinding".to_string(),
            "plugins/libpathfinding.so".to_string(),
        );
        let manifest = runtime_manifest_with_native_plugins(native_plugins);

        let toml = toml::to_string_pretty(&manifest).unwrap();
        assert!(
            toml.contains("[native_plugins]"),
            "runtime.toml should contain a [native_plugins] table, got:\n{toml}"
        );
        assert!(
            toml.contains(r#"pathfinding = "plugins/libpathfinding.so""#),
            "runtime.toml should contain the plugin entry, got:\n{toml}"
        );

        let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
        assert_eq!(
            round_tripped
                .native_plugins
                .get("pathfinding")
                .map(String::as_str),
            Some("plugins/libpathfinding.so")
        );
    }

    #[test]
    fn runtime_manifest_omits_empty_native_plugins_table() {
        let manifest = runtime_manifest_with_native_plugins(std::collections::HashMap::new());

        let toml = toml::to_string_pretty(&manifest).unwrap();
        assert!(
            !toml.contains("[native_plugins]"),
            "empty native_plugins should be skipped, got:\n{toml}"
        );

        let round_tripped: RuntimeManifest = toml::from_str(&toml).unwrap();
        assert!(round_tripped.native_plugins.is_empty());
    }
}
