use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[cfg(test)]
use acacia_app::{PlayerConfig, WebCanvasResizePolicy};
use acacia_engine_packages::{
    platform_build_target, ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE,
};
use acacia_import::ImporterRegistry;
use acacia_project::manifest::ProjectManifest;

use crate::error::BuildError as CliError;
use crate::platform::{BuildProfile, TargetPlatform};

#[path = "build/browser_wasm.rs"]
mod browser_wasm;
#[path = "build/content_groups.rs"]
mod content_groups;
#[path = "build/managed.rs"]
mod managed;
#[path = "build/managed_tools.rs"]
mod managed_tools;
#[path = "build/native_plugins.rs"]
mod native_plugins;
#[path = "build/packages.rs"]
mod packages;
#[path = "build/runtime.rs"]
mod runtime;
#[path = "build/runtime_manifest.rs"]
mod runtime_manifest;
#[path = "build/wasm.rs"]
mod wasm;
#[path = "build/web_bundle.rs"]
mod web_bundle;
#[path = "build/web_managed.rs"]
mod web_managed;
#[cfg(test)]
use browser_wasm::clean_browser_wasm_publish_cache;
use content_groups::{step_generate_catalog, step_pack_content_groups};
#[cfg(test)]
use managed::msbuild_property_arg;
use managed::step_compile_csharp;
#[cfg(test)]
use managed_tools::inject_source_generator_targets_with_extra_compile;
use native_plugins::step_build_native_plugins;
use packages::step_resolve_packages;
#[cfg(test)]
use runtime::{
    prune_non_runtime_script_artifacts, runtime_cargo_features_for_build, runtime_cargo_subcommand,
    runtime_cargo_target_args,
};
use runtime::{step_compile_runtime, step_link};
use runtime_manifest::{
    step_copy_project_settings, step_write_runtime_manifest, validated_startup_world_path,
};
#[cfg(test)]
use wasm::locked_wasm_bindgen_version_from_str;
#[cfg(test)]
use web_bundle::{copy_web_public_assets, write_web_bundle_files};
#[cfg(test)]
use web_managed::emit_web_browser_exports_cs;
#[cfg(test)]
use web_managed::write_dotnet_boot_config;

pub struct BuildContext {
    pub project_dir: PathBuf,
    pub manifest: ProjectManifest,
    pub engine_packages: ResolvedEnginePackages,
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
        let engine_packages = manifest.resolve_engine_packages()?;
        let build_dir = project_dir
            .join("build")
            .join(target.as_str())
            .join(profile.cargo_profile());
        let cache_dir = project_dir.join(".acacia-cache");
        let asset_dir = project_dir.join("assets");

        Ok(Self {
            project_dir: project_dir.to_path_buf(),
            manifest,
            engine_packages,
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

fn validate_platform_build_package(
    target: TargetPlatform,
    packages: &ResolvedEnginePackages,
) -> Result<(), CliError> {
    let Some(platform_target) = platform_build_target(target.package_token()) else {
        return Ok(());
    };
    if !packages.contains(PLATFORM_BUILD_PACKAGE) {
        return Err(CliError::Other(format!(
            "target platform '{}' requires engine package '{}'",
            platform_target.token, PLATFORM_BUILD_PACKAGE
        )));
    }
    if !packages.contains(platform_target.package_id) {
        return Err(CliError::Other(format!(
            "target platform '{}' requires engine package '{}'",
            platform_target.token, platform_target.package_id
        )));
    }
    Ok(())
}

pub fn cmd_build(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    headless: bool,
) -> Result<(), CliError> {
    let mut ctx = BuildContext::new_with_headless(project_dir, profile, target, headless)?;
    validate_platform_build_package(ctx.target, &ctx.engine_packages)?;

    eprintln!(
        "building {} for {} ({}{})",
        ctx.manifest.project.name,
        ctx.target.as_str(),
        ctx.profile.cargo_profile(),
        if ctx.headless { ", headless" } else { "" },
    );

    step_resolve_packages(&mut ctx)?;
    reset_build_data_dir(&ctx)?;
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

fn reset_build_data_dir(ctx: &BuildContext) -> Result<(), CliError> {
    let data_dir = ctx.build_dir.join("data");
    if data_dir.exists() {
        std::fs::remove_dir_all(&data_dir)?;
    }
    std::fs::create_dir_all(&data_dir)?;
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

fn step_import(ctx: &BuildContext) -> Result<(), CliError> {
    eprintln!("step 2/14: importing assets...");

    if !ctx.asset_dir.exists() {
        eprintln!("  no assets/ directory, skipping import");
        return Ok(());
    }

    let platform_profile = ctx.target.platform_profile();
    let mut pipeline =
        ImporterRegistry::with_profile_and_packages(platform_profile.clone(), &ctx.engine_packages)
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
            && (!manifest.exports.assets.is_empty() || !manifest.exports.worlds.is_empty())
        {
            return Err(CliError::Other(format!(
                "package '{name}' declares asset or world exports but has no assets.registry entries"
            )));
        }

        // Validate cross-boundary asset references in the package's node files.
        let worlds_dir = dir.join("node_assets");
        let mut all_refs = Vec::new();
        if worlds_dir.exists() {
            for entry in walk_files(&worlds_dir)? {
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

    let mut packed_outputs: HashSet<PathBuf> = HashSet::new();
    let mut count = 0;

    let trees_dir = ctx.asset_dir.join("worlds");
    if trees_dir.exists() {
        for entry in walk_files(&trees_dir)? {
            if entry.extension().and_then(|e| e.to_str()) == Some("acacia") {
                let out_path = pack_node_file(ctx, &entry)?;
                if packed_outputs.insert(out_path) {
                    count += 1;
                }
            }
        }
    } else {
        eprintln!("  no worlds/ directory, skipping");
    }

    if let Some(startup_world) = ctx.manifest.build.startup_world.as_deref() {
        let startup_path = startup_world_source_path(ctx, startup_world)?;
        let out_path = pack_node_file(ctx, &startup_path)?;
        if packed_outputs.insert(out_path) {
            count += 1;
        }
    }

    eprintln!("  packed {count} nodes");
    Ok(())
}

fn pack_node_file(ctx: &BuildContext, source_path: &Path) -> Result<PathBuf, CliError> {
    let content = std::fs::read_to_string(source_path)?;
    let tree_file = acacia_node::parse_node_file(&content)
        .map_err(|e| CliError::Other(format!("failed to parse {}: {e}", source_path.display())))?;
    let (tree_file, _) = acacia_node::expand_project_node_instances(tree_file, &ctx.project_dir)
        .map_err(|e| CliError::Other(format!("failed to expand {}: {e}", source_path.display())))?;
    let mut out_path = ctx
        .build_dir
        .join("data")
        .join(asset_relative_path(ctx, source_path)?);
    out_path.set_extension("bin");
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bin = acacia_node::binary::write_binary(&tree_file)
        .map_err(|e| CliError::Other(format!("failed to pack {}: {e}", source_path.display())))?;
    std::fs::write(&out_path, &bin)?;
    Ok(out_path)
}

fn startup_world_source_path(ctx: &BuildContext, path: &str) -> Result<PathBuf, CliError> {
    let project_relative = validated_startup_world_path(path)?;
    let asset_relative = project_relative
        .strip_prefix("assets")
        .map_err(|_| CliError::Other("startup_world must be under assets/".to_string()))?;
    if asset_relative.as_os_str().is_empty() {
        return Err(CliError::Other(
            "startup_world must point to a .acacia file under assets/".to_string(),
        ));
    }
    Ok(ctx.project_dir.join(project_relative))
}

fn asset_relative_path(ctx: &BuildContext, source_path: &Path) -> Result<PathBuf, CliError> {
    source_path
        .strip_prefix(&ctx.asset_dir)
        .map(Path::to_path_buf)
        .map_err(|_| {
            CliError::Other(format!(
                "node file {} is outside assets/",
                source_path.display()
            ))
        })
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn resolve_engine_paths() -> Option<acacia_project::scaffold::EnginePaths> {
    use acacia_project::scaffold::EnginePaths;

    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        candidates.push(PathBuf::from(dir));
    }

    let workspace_root = workspace_root();
    candidates.push(workspace_root.join("dotnet/Acacia/Engine/bin/Debug/net10.0"));
    candidates.push(workspace_root.join("dotnet/Acacia/SourceGenerator/bin/Debug/netstandard2.0"));

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("lib/dotnet"))
        {
            candidates.push(dir);
        }
    }

    let mut engine_dll: Option<PathBuf> = None;
    for candidate in &candidates {
        let path = candidate.join("Acacia.Engine.dll");
        if path.exists() {
            engine_dll = Some(path);
            break;
        }
    }

    let engine_dll = engine_dll?;

    let mut source_generator_dll: Option<PathBuf> = None;
    for candidate in &candidates {
        for sub in &[
            "Acacia.SourceGenerator.dll",
            "analyzers/Acacia.SourceGenerator.dll",
        ] {
            let path = candidate.join(sub);
            if path.exists() {
                source_generator_dll = Some(path);
                break;
            }
        }
        if source_generator_dll.is_some() {
            break;
        }
    }

    if source_generator_dll.is_none() {
        eprintln!("warning: Acacia.SourceGenerator.dll not found; source generator will not be available.");
    }

    Some(EnginePaths {
        engine_dll,
        source_generator_dll,
    })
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
        TargetPlatform::Linux
        | TargetPlatform::SteamOS
        | TargetPlatform::Fedora
        | TargetPlatform::Ubuntu => {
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
        TargetPlatform::Ios | TargetPlatform::IosSimulator => {
            crate::bundle::bundle_ios(&output_dir, app_name, linked_dir, ctx.target)?;
            eprintln!(
                "  bundled iOS Xcode-ready project ({}) to {}",
                ctx.target.as_str(),
                output_dir.display()
            );
        }
        TargetPlatform::Web => {
            web_bundle::bundle_web(ctx, linked_dir, &output_dir, app_name)?;
            eprintln!("  bundled web app to {}", output_dir.display());
        }
    }

    Ok(output_dir)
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
#[path = "build/tests.rs"]
mod tests;
