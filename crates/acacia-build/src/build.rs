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
use browser_wasm::{
    build_browser_engine_dll, clean_browser_wasm_publish_cache,
    stage_relinked_browser_native_assets,
};
use content_groups::{step_generate_catalog, step_pack_content_groups};
use managed_tools::{
    ensure_source_generator_dll, generate_field_map_for_nativeaot,
    generate_field_map_from_debug_il, inject_source_generator_targets,
    inject_source_generator_targets_with_extra_compile, managed_assembly_name,
    msbuild_absolute_path, run_field_scanner_if_assembly_exists, run_field_scanner_required,
};
use native_plugins::step_build_native_plugins;
use packages::step_resolve_packages;
use runtime::{nativeaot_toolchain_path_prepends, step_compile_runtime, step_link};
#[cfg(test)]
use runtime::{
    prune_non_runtime_script_artifacts, runtime_cargo_features_for_build, runtime_cargo_subcommand,
    runtime_cargo_target_args,
};
use runtime_manifest::{
    step_copy_project_settings, step_write_runtime_manifest, validated_startup_world_path,
};
#[cfg(test)]
use wasm::locked_wasm_bindgen_version_from_str;
#[cfg(test)]
use web_bundle::{copy_web_public_assets, write_web_bundle_files};
#[cfg(test)]
use web_managed::emit_web_browser_exports_cs;
use web_managed::{
    web_cache_token_for_files, write_dotnet_boot_config, write_web_bridge_artifacts,
    write_web_managed_config,
};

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

fn managed_engine_package_defines(ctx: &BuildContext) -> String {
    acacia_engine_packages::managed_engine_package_defines(&ctx.engine_packages)
}

fn msbuild_property_arg(name: &str, value: &str) -> String {
    format!("-p:{name}={}", msbuild_escape_property_value(value))
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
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
            refresh_project_directory_build_props(&ctx)?;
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

    refresh_project_directory_build_props(&ctx)?;
    let package_defines = managed_engine_package_defines(ctx);

    // The managed runtime hosting mode is chosen by the TARGET, not the profile.
    // Desktop (Windows/macOS/Linux) always hosts CoreCLR (JIT): a dev build is
    // framework-dependent for fast iteration, a release build is published
    // self-contained (the whole .NET runtime bundled, ReadyToRun-precompiled) so
    // players need nothing installed. Device targets that cannot JIT (Android has
    // no CoreCLR, iOS forbids JIT) always AOT-compile, regardless of profile.
    let use_aot = ctx.target.requires_nativeaot();
    let nativeaot_path_prepends = nativeaot_toolchain_path_prepends(ctx.target)?;

    if !use_aot {
        match ctx.profile {
            BuildProfile::Dev => {
                build_coreclr_project(
                    &csproj,
                    &output_dir,
                    "Debug",
                    &ctx.cache_dir.join("field-scanner/project"),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (framework-dependent) script build complete");
            }
            BuildProfile::Release => {
                publish_coreclr_self_contained(
                    &csproj,
                    &output_dir,
                    ctx.target.dotnet_rid(),
                    &ctx.cache_dir.join("field-scanner/project"),
                    &package_defines,
                )?;
                eprintln!("  CoreCLR (self-contained, ReadyToRun) script publish complete");
            }
        }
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
            .runtime_identifier(ctx.target.dotnet_rid())
            .msbuild_property("AcaciaEnginePackageDefines", package_defines.clone())
            .prepend_path(nativeaot_path_prepends.clone());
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
            &package_defines,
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

        if !use_aot {
            let package_output_dir = output_dir.join(&assembly_name);
            build_coreclr_project(
                &pkg_csproj,
                &package_output_dir,
                "Debug",
                &ctx.cache_dir
                    .join("field-scanner/packages")
                    .join(&assembly_name),
                &package_defines,
            )?;
        } else {
            let builder = acacia_scripting_build::NativeAotBuilder::new(&pkg_csproj)
                .output_dir(&output_dir)
                .configuration("Release")
                .runtime_identifier(ctx.target.dotnet_rid())
                .msbuild_property("AcaciaEnginePackageDefines", package_defines.clone())
                .prepend_path(nativeaot_path_prepends.clone());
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

fn refresh_project_directory_build_props(ctx: &BuildContext) -> Result<(), CliError> {
    let paths = match resolve_engine_paths() {
        Some(paths) => paths,
        None => {
            ensure_engine_dll_for_scripts()?;
            resolve_engine_paths().ok_or_else(|| {
                CliError::Other(
                    "Acacia.Engine.dll not found; build dotnet/Acacia/Engine or set ACACIA_ENGINE_DIR"
                        .to_string(),
                )
            })?
        }
    };
    let props_project_dir = ctx
        .project_dir
        .canonicalize()
        .unwrap_or_else(|_| ctx.project_dir.to_path_buf());
    let package_defines = managed_engine_package_defines(ctx);
    acacia_project::scaffold::generate_directory_build_props(
        &props_project_dir,
        &paths,
        &package_defines,
    )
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
    package_defines: &str,
) -> Result<(), CliError> {
    std::fs::create_dir_all(output_dir)?;

    // The script csproj only needs to reference Acacia.Engine -- we silently
    // attach the source generator here so the user's project doesn't have
    // to know about engine-internal analyzers. Without this the FieldScanner
    // step downstream fails with "Generated ECS field manifest not found".
    let injected_targets = inject_source_generator_targets(csproj)?;

    let mut command = std::process::Command::new("dotnet");
    command
        .arg("build")
        .arg(csproj)
        .arg("-c")
        .arg(configuration)
        .arg("-o")
        .arg(output_dir)
        .arg("-p:GenerateRuntimeConfigurationFiles=true");
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let build_status = command.output();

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

    run_field_scanner_required(csproj, output_dir, field_scan_output_dir)
}

/// Publish the game's C# scripts as a self-contained CoreCLR (JIT) payload for a
/// desktop release build.
///
/// Unlike the framework-dependent dev build, this bundles the entire .NET
/// runtime — CoreCLR, `libhostfxr`, and the framework assemblies — next to the
/// game assembly, so a shipped game needs nothing installed on the player's
/// machine, and precompiles the framework with ReadyToRun (crossgen2) to cut
/// JIT startup cost. The runtime resolves this bundled `libhostfxr` because it
/// sits in the same directory as the game's `*.runtimeconfig.json`.
///
/// `GenerateRuntimeConfigurationFiles=true` is required: a class-library project
/// emits no `*.runtimeconfig.json` by default, but on a `--self-contained`
/// publish the generated config carries `includedFrameworks`, which tells the
/// bundled hostfxr to resolve CoreCLR from this directory rather than a shared
/// framework. The runtime loader keys managed hosting on that config's presence.
///
/// Like a CoreCLR build, the published `GameAssembly.dll` is still IL (ReadyToRun
/// adds precompiled native code alongside it, it does not strip the IL), so
/// `Acacia.FieldScanner` reflects over it directly here — no separate IL build is
/// needed (that dance is only required for NativeAOT, which emits no IL).
fn publish_coreclr_self_contained(
    csproj: &Path,
    output_dir: &Path,
    rid: &str,
    field_scan_output_dir: &Path,
    package_defines: &str,
) -> Result<(), CliError> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)?;
    }
    std::fs::create_dir_all(output_dir)?;

    // Attach the Acacia source generator (GeneratedRuntimeBootstrap + the ECS
    // field manifest the FieldScanner needs), exactly as the dev CoreCLR build
    // does. Without it the user assembly has no managed hosting surface.
    let injected_targets = inject_source_generator_targets(csproj)?;

    let mut command = std::process::Command::new("dotnet");
    command
        .arg("publish")
        .arg(csproj)
        .arg("-c")
        .arg("Release")
        .arg("-r")
        .arg(rid)
        .arg("--self-contained")
        .arg("true")
        .arg("-p:PublishReadyToRun=true")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg("-o")
        .arg(output_dir);
    if !package_defines.is_empty() {
        command.arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            package_defines,
        ));
    }
    let publish_status = command.output();

    // Always tear down the injected targets file before propagating errors so a
    // cleanup failure can't mask the actual publish error.
    let _ = injected_targets.cleanup();

    let output = publish_status
        .map_err(|e| CliError::Other(format!("failed to run dotnet publish: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(CliError::Other(format!(
            "dotnet publish (self-contained CoreCLR) failed: stdout: {}\nstderr: {}",
            stdout.trim(),
            stderr.trim()
        )));
    }

    run_field_scanner_required(csproj, output_dir, field_scan_output_dir)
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
    let host_js_arg = msbuild_absolute_path(&host_js)?;
    let bridge_c_arg = msbuild_absolute_path(&bridge_c)?;
    let package_defines = managed_engine_package_defines(ctx);

    clean_browser_wasm_publish_cache(&ctx.project_dir, csproj, configuration)?;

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
        .arg(format!("-p:WasmMainJSPath={}", host_js_arg.display()))
        .arg("-p:AcaciaBrowser=true")
        .arg(msbuild_property_arg(
            "AcaciaEnginePackageDefines",
            &package_defines,
        ))
        .arg(format!("-p:AcaciaWebBridgeC={}", bridge_c_arg.display()))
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
        &package_defines,
    )?;
    let assembly_name = managed_assembly_name(csproj);
    let browser_runtime_token = web_cache_token_for_files(
        output_dir,
        &[
            "dotnet.native.wasm",
            "dotnet.native.js",
            "dotnet.runtime.js",
            "dotnet.diagnostics.js",
        ],
    )?;
    write_dotnet_boot_config(output_dir, &assembly_name, Some(&browser_runtime_token))?;
    write_web_managed_config(output_dir, &assembly_name)?;
    std::fs::copy(&bridge_js, output_dir.join("acacia_web_bridge.js"))?;
    Ok(())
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
