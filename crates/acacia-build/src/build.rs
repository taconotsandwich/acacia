use std::path::{Path, PathBuf};

#[cfg(test)]
use acacia_app::{PlayerConfig, WebCanvasResizePolicy};
use acacia_project::manifest::NativePluginSource;

use crate::error::BuildError as CliError;
use crate::platform::{
    BuildProfile, ManagedRuntimeRequest, TargetPlatform, validate_managed_mode_override,
};

#[path = "build/assets.rs"]
mod assets;
#[path = "build/audio_toolchain.rs"]
mod audio_toolchain;
#[path = "build/authoring_registry.rs"]
mod authoring_registry;
#[path = "build/browser_wasm.rs"]
mod browser_wasm;
#[path = "build/bundle_step.rs"]
mod bundle_step;
#[path = "build/cargo_graph.rs"]
mod cargo_graph;
#[path = "build/cargo_jobs.rs"]
mod cargo_jobs;
#[path = "build/content_group_assets.rs"]
mod content_group_assets;
#[path = "build/content_group_format.rs"]
mod content_group_format;
#[path = "build/content_groups.rs"]
mod content_groups;
#[cfg_attr(not(test), allow(dead_code))]
#[path = "build/content_image.rs"]
mod content_image;
#[path = "build/context.rs"]
mod context;
#[path = "build/dotnet_command.rs"]
mod dotnet_command;
#[path = "build/embedded_host.rs"]
mod embedded_host;
#[path = "build/engine_paths.rs"]
mod engine_paths;
#[path = "build/gamepad.rs"]
mod gamepad;
#[path = "build/host_config.rs"]
mod host_config;
#[path = "build/import_lifetime.rs"]
mod import_lifetime;
#[path = "build/managed.rs"]
mod managed;
#[path = "build/managed_coreclr.rs"]
mod managed_coreclr;
#[path = "build/managed_metadata.rs"]
mod managed_metadata;
#[path = "build/managed_msbuild.rs"]
mod managed_msbuild;
#[path = "build/managed_packages.rs"]
mod managed_packages;
#[path = "build/managed_source_generator.rs"]
mod managed_source_generator;
#[path = "build/managed_testing.rs"]
mod managed_testing;
pub use managed_testing::compile_managed_project_tests;
#[path = "build/managed_weaver.rs"]
mod managed_weaver;
#[path = "build/native_plugins.rs"]
mod native_plugins;
#[path = "build/no_std_host.rs"]
mod no_std_host;
#[path = "build/node_capabilities.rs"]
mod node_capabilities;
#[path = "build/package_dependencies.rs"]
mod package_dependencies;
#[path = "build/packages.rs"]
mod packages;
#[path = "build/particle_validation.rs"]
mod particle_validation;
#[path = "build/player_testing.rs"]
mod player_testing;
#[path = "build/profile_options.rs"]
mod profile_options;
pub use player_testing::{TestPlayerBuild, TestPlayerBuildOptions, build_packaged_project_tests};
#[path = "build/progress.rs"]
mod progress;
#[path = "build/project_play.rs"]
mod project_play;
mod release_paths;
#[path = "build/release_profile.rs"]
mod release_profile;
#[path = "build/runtime.rs"]
mod runtime;
#[path = "build/runtime_cache.rs"]
mod runtime_cache;
#[path = "build/runtime_manifest.rs"]
mod runtime_manifest;
#[path = "build/runtime_stage.rs"]
mod runtime_stage;
#[path = "build/runtime_toolchain.rs"]
mod runtime_toolchain;
#[path = "build/scripting_package.rs"]
mod scripting_package;
#[path = "build/shader_validation.rs"]
mod shader_validation;
#[path = "build/size_report.rs"]
mod size_report;
#[path = "build/wasm.rs"]
mod wasm;
#[path = "build/web_boot.rs"]
mod web_boot;
#[path = "build/web_bridge.rs"]
mod web_bridge;
#[path = "build/web_bundle.rs"]
mod web_bundle;
#[path = "build/web_managed.rs"]
mod web_managed;
pub use acacia_asset::ImportRole;
#[cfg(test)]
use acacia_fs::{WalkOptions, copy_dir_recursive, walk_files};
use assets::{
    project_import_service_for_build, reset_build_data_dir, step_import, step_merge_package_assets,
    step_pack_nodes, step_validate_project_audio_buses,
};
#[cfg(test)]
use browser_wasm::{clean_browser_wasm_publish_cache, stage_browser_wasm_release_runtime};
use bundle_step::step_bundle;
use content_groups::{step_generate_catalog, step_pack_content_groups};
pub use context::{BuildContext, OwnedHostSelection};
use context::{validate_engine_package_target_support, validate_platform_build_package};
use engine_paths::{resolve_engine_paths, workspace_root};
use host_config::validate_host_build_config;
mod window_config;
use import_lifetime::finish_import_service;
#[cfg(test)]
use managed::managed_engine_package_defines_for_build;
use managed::step_compile_csharp;
#[cfg(test)]
use managed_msbuild::msbuild_property_arg;
#[cfg(test)]
use managed_source_generator::{
    inject_source_generator_targets, inject_source_generator_targets_with_extra_compile,
};
use native_plugins::step_build_native_plugins;
use packages::step_resolve_packages;
use progress::{BuildProgress, BuildStage};
use release_profile::validate_release_build_config;
use runtime::step_compile_runtime;
#[cfg(test)]
use runtime::{
    acquire_host_runtime_build_lock, dynamic_plugin_cargo_features, runtime_cargo_feature_arg,
    runtime_cargo_features_for_build, runtime_cargo_package, runtime_cargo_subcommand,
    runtime_cargo_target_args, runtime_uses_host_target, snapshot_host_runtime_artifact,
};
use runtime_manifest::{step_copy_project_settings, step_write_runtime_manifest};
#[cfg(test)]
use runtime_stage::prune_non_runtime_script_artifacts;
use runtime_stage::step_link;
use scripting_package::validate_scripting_package_for_build;
#[cfg(test)]
use scripting_package::{ScriptingValidation, validate_scripting_package};
use shader_validation::step_build_shader_library;
#[cfg(test)]
use shader_validation::step_validate_engine_shaders;
pub use size_report::SizeReportOptions;
use size_report::step_size_report;
#[cfg(test)]
use wasm::locked_wasm_bindgen_version_from_str;
#[cfg(test)]
use web_boot::write_dotnet_boot_config;
#[cfg(test)]
use web_bridge::emit_web_browser_exports_cs;
#[cfg(test)]
use web_bundle::{
    WebAssetManifest, WebAssetManifestEntry, copy_web_public_assets, write_web_asset_manifest,
    write_web_bundle_files,
};

fn dotnet_sdk(ctx: &BuildContext) -> Result<acacia_scripting_build::DotnetSdk, CliError> {
    acacia_scripting_build::ensure_pinned_dotnet_sdk(&ctx.dotnet_control()).map_err(Into::into)
}

#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    /// Product bundlers can select runtime-only plugin features without rewriting
    /// the authored project. Importer features must be declared in the manifest.
    pub native_plugin_features: std::collections::BTreeMap<
        String,
        acacia_project::native_plugin_features::NativePluginFeatures,
    >,
    /// Optional informational bundle-size report. Normal builds do not scan
    /// bundle bytes.
    pub size_report: Option<SizeReportOptions>,
    /// Optional managed-runtime override for supported release targets.
    pub managed_mode: Option<ManagedRuntimeRequest>,
    /// Named `[build.host.<name>]` profile selected by `--host`.
    pub host: Option<String>,
    /// Import worker for the project's assets. A product bundler that builds
    /// its own worker names it; `None` uses the one beside the running host.
    pub import_worker: Option<PathBuf>,
    /// Where the finished bundle goes in place of the build directory's
    /// `bundle/`, for a product bundler that keeps app bundles out of the
    /// source tree.
    pub bundle_dir: Option<PathBuf>,
    /// Override the project-relative startup node for this build only.
    pub startup_node_asset: Option<String>,
    /// Requested AOT state; fixed targets must agree with their runtime.
    pub aot: Option<bool>,
    /// The user overrides the entry point read from its environment.
    pub overrides: crate::EnvOverrides,
}

pub fn cmd_build(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
) -> Result<(), CliError> {
    cmd_build_with_options(project_dir, profile, target, role, BuildOptions::default())
}

pub fn cmd_build_with_options(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
    options: BuildOptions,
) -> Result<(), CliError> {
    build_project(project_dir, profile, target, role, options).map(|_| ())
}

/// Build the normal authored project and return its bundle output directory.
pub fn build_project(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
    options: BuildOptions,
) -> Result<PathBuf, CliError> {
    if role == ImportRole::Editor {
        return Err(CliError::Other(
            "editor import role cannot produce a player build".to_string(),
        ));
    }
    if role == ImportRole::Server && !target.supports_server_build() {
        return Err(CliError::Other(format!(
            "target '{}' does not support dedicated server builds",
            target.package_token()
        )));
    }

    import_lifetime::check_import_store_available(project_dir)?;

    let ctx = match role {
        ImportRole::Client => {
            BuildContext::new_with_host(project_dir, profile, target, options.host.as_deref())?
        }
        ImportRole::Server => BuildContext::new_server_with_host(
            project_dir,
            profile,
            target,
            options.host.as_deref(),
        )?,
        ImportRole::Editor => unreachable!("editor role was rejected above"),
    };
    build_context(ctx, options)
}

fn build_context(mut ctx: BuildContext, options: BuildOptions) -> Result<PathBuf, CliError> {
    ctx.import_worker = options.import_worker.clone();
    ctx.codesign_identity = options.overrides.codesign_identity.clone();
    let managed_mode = profile_options::apply(&mut ctx, &options)?;
    for (key, features) in &options.native_plugin_features {
        let plugin = ctx.manifest.native_plugins.get_mut(key).ok_or_else(|| {
            CliError::Other(format!(
                "native plugin feature selection names undeclared plugin '{key}'"
            ))
        })?;
        if plugin.importers {
            return Err(CliError::Other(format!(
                "plugin '{key}' provides importers; select its features in acacia.toml so asset imports and runtime builds use the same graph"
            )));
        }
        let NativePluginSource::Crate {
            features: selected, ..
        } = &mut plugin.source
        else {
            return Err(CliError::Other(format!(
                "plugin '{key}' ships a built library, which has no features to select"
            )));
        };
        *selected = features.clone();
    }
    validate_host_build_config(&ctx, managed_mode.is_some())?;
    window_config::validate_window_build_config(
        ctx.target,
        !ctx.is_server()
            && !ctx.host_kind().is_no_std()
            && ctx.engine_packages.contains("acacia-window"),
        &ctx.manifest.build.features,
    )?;
    if ctx.profile == BuildProfile::Release || ctx.uses_audio_worklet() {
        let host_profile_name = ctx.host_selection.profile().map_or("std", |(name, _)| name);
        validate_release_build_config(
            &ctx,
            &release_profile::runtime_build_config(&ctx),
            ctx.uses_audio_worklet(),
            ctx.host_kind(),
            host_profile_name,
        )?;
    }
    // An explicit `--managed-mode` override is only meaningful for desktop
    // release builds; reject it up front (before any build work) for web,
    // device, and dev-profile builds where the runtime is fixed. The manifest
    // `[scripting].runtime` value is deliberately NOT validated here — it keeps
    // its existing behavior of being ignored where inapplicable.
    if let Some(mode) = managed_mode {
        validate_managed_mode_override(ctx.target, ctx.profile, mode)
            .map_err(|err| CliError::Other(err.to_string()))?;
        ctx.managed_mode_override = Some(mode);
    }
    validate_platform_build_package(ctx.target, &ctx.engine_packages)?;
    validate_engine_package_target_support(ctx.target, &ctx.engine_packages, ctx.role)?;

    eprintln!(
        "building {} for {} ({})",
        ctx.manifest.project.name,
        ctx.target.as_str(),
        if ctx.is_server() {
            format!("{}, server", ctx.profile.cargo_profile())
        } else {
            ctx.profile.cargo_profile().to_string()
        },
    );
    eprintln!("engine: {}", ctx.engine_identity);
    eprintln!(
        "engine components ({}):",
        ctx.engine_packages.enabled().len()
    );
    for component in ctx.engine_packages.enabled() {
        eprintln!("  {component}");
    }

    // Reconcile the `acacia-script-cs` package against the presence of C# sources
    // before any expensive step: a package-off build with a `.csproj` is a hard
    // error (the managed code would be silently dropped), and an enabled host with
    // no sources gets a one-time strippable hint. The other two combos are inert.
    validate_scripting_package_for_build(&ctx)?;

    let mut progress = BuildProgress::stderr(options.size_report.is_some());
    progress.run(BuildStage::ResolvePackages, || {
        step_resolve_packages(&mut ctx)
    })?;
    let import_service = progress.run(BuildStage::ImportAssets, || {
        reset_build_data_dir(&ctx)?;
        let import_service = project_import_service_for_build(&ctx)?;
        if let Err(error) = step_import(&ctx, &import_service) {
            return finish_import_service(&import_service, Err(error));
        }
        Ok(import_service)
    })?;
    let imported = (|| {
        progress.run(BuildStage::MergePackageAssets, || {
            step_merge_package_assets(&ctx, &import_service)
        })?;
        progress.run(BuildStage::ValidateAudioBuses, || {
            step_validate_project_audio_buses(&ctx)
        })?;
        let managed = progress.run(BuildStage::CompileScripts, || step_compile_csharp(&ctx))?;
        let shaders = progress.run(BuildStage::CompileShaders, || {
            step_build_shader_library(&ctx)
        })?;
        progress.run(BuildStage::BuildNativePlugins, || {
            step_build_native_plugins(&mut ctx)
        })?;
        progress.run(BuildStage::WriteRuntimeManifest, || {
            step_write_runtime_manifest(&ctx)
        })?;
        progress.run(BuildStage::StageProjectSettings, || {
            step_copy_project_settings(&ctx)
        })?;
        // Derive runtime capabilities from the nodes that will ship.
        let node_capabilities = progress.run(BuildStage::PackNodes, || {
            let packed = step_pack_nodes(&ctx, &import_service)?;
            particle_validation::validate_particle_emitters(
                &shaders.particle_effects,
                packed.particle_emitters(),
            )?;
            Ok(packed)
        })?;
        Ok((managed, shaders, node_capabilities))
    })();
    let (managed, shaders, node_capabilities) = finish_import_service(&import_service, imported)?;
    drop(import_service);
    // Resolve decoder features from the same catalog the player will load.
    progress.run(BuildStage::PackContentGroups, || {
        step_pack_content_groups(&ctx, &shaders.project_assets)
    })?;
    progress.run(BuildStage::GenerateCatalog, || step_generate_catalog(&ctx))?;
    let runtime_dir = progress.run(BuildStage::CompileRuntime, || {
        step_compile_runtime(
            &mut ctx,
            shaders.library_path.as_deref(),
            &node_capabilities,
        )
    })?;
    let linked_dir = progress.run(BuildStage::StagePlayer, || {
        step_link(
            &ctx,
            &runtime_dir,
            &managed.scripts_dir,
            managed.coreclr_entry_assembly.as_deref(),
        )
    })?;
    let bundle_dir = progress.run(BuildStage::BundlePlayer, || {
        step_bundle(&ctx, &linked_dir, managed.host_mode)
    })?;

    eprintln!("build output: {}", ctx.build_dir.display());
    if let Some(size_options) = options.size_report.as_ref() {
        progress.run(BuildStage::MeasureBundle, || {
            step_size_report(&ctx, &bundle_dir, size_options);
            Ok(())
        })?;
    }
    Ok(bundle_dir)
}

#[cfg(test)]
#[path = "tests/build/mod.rs"]
mod tests;
