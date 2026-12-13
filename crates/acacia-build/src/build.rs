use std::path::{Path, PathBuf};

#[cfg(test)]
use acacia_app::{PlayerConfig, WebCanvasResizePolicy};
use acacia_project::manifest::NativePluginSource;

use crate::error::BuildError as CliError;
use crate::platform::{BuildProfile, ManagedHostMode, TargetPlatform, validate_managed_mode_override};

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
#[path = "build/dotnet_output.rs"]
mod dotnet_output;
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
#[path = "build/native_build.rs"]
mod native_build;
#[path = "build/native_plugins.rs"]
mod native_plugins;
#[path = "build/no_std_host.rs"]
mod no_std_host;
#[path = "build/node_capabilities.rs"]
mod node_capabilities;
#[path = "build/node_validation.rs"]
mod node_validation;
pub use node_validation::NodeComponentValidator;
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
#[path = "build/sdk_prepare.rs"]
mod sdk_prepare;
pub use sdk_prepare::{SdkPrepareOptions, SdkPrepareOutput, prepare_sdk};
#[path = "build/shader_validation.rs"]
mod shader_validation;
#[path = "build/size_report.rs"]
mod size_report;
#[path = "build/stale_outputs.rs"]
mod stale_outputs;
#[path = "build/wasm.rs"]
mod wasm;
#[path = "build/web_boot.rs"]
mod web_boot;
#[path = "build/web_bridge.rs"]
mod web_bridge;
#[path = "build/web_bundle.rs"]
mod web_bundle;
pub use web_bundle::WEB_ASSET_MANIFEST_VERSION;
#[path = "build/web_managed.rs"]
mod web_managed;
#[path = "build/zone_validation.rs"]
mod zone_validation;
pub use acacia_asset::ImportRole;
#[cfg(test)]
use acacia_fs::{WalkOptions, copy_dir_recursive, walk_files};
use assets::{
    project_import_service_for_build, reset_build_data_dir, step_import, step_merge_package_assets, step_pack_nodes,
    step_validate_project_audio_buses,
};
#[cfg(test)]
use browser_wasm::{prepare_browser_wasm_publish_cache, stage_browser_wasm_release_runtime};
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
use native_build::step_run_native_build_steps;
use native_plugins::step_build_native_plugins;
use packages::step_resolve_packages;
use progress::{BuildProgress, BuildStage};
use release_profile::validate_release_build_config;
use runtime::step_compile_runtime;
#[cfg(test)]
use runtime::{
    DylibPluginMode, runtime_cargo_features_for_build, runtime_cargo_subcommand, runtime_cargo_target_args,
    runtime_uses_host_target, snapshot_host_runtime_artifact,
};
use runtime_manifest::{step_copy_project_settings, step_write_runtime_manifest};
#[cfg(test)]
use runtime_stage::prune_non_runtime_script_artifacts;
use runtime_stage::step_link;
use scripting_package::validate_scripting_package_for_build;
#[cfg(test)]
use scripting_package::{ScriptingValidation, validate_scripting_package};
use shader_validation::step_build_shader_library;
#[cfg(all(test, feature = "acacia-rendering"))]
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
    WebAssetManifest, WebAssetManifestEntry, copy_web_public_assets, write_web_asset_manifest, write_web_bundle_files,
};

fn dotnet_sdk(ctx: &BuildContext) -> Result<acacia_scripting_build::DotnetSdk, CliError> {
    acacia_scripting_build::ensure_pinned_dotnet_sdk(&ctx.dotnet_control()).map_err(Into::into)
}

#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    /// Product bundlers can select runtime-only plugin features without rewriting
    /// the authored project. Importer features must be declared in the manifest.
    pub native_plugin_features:
        std::collections::BTreeMap<String, acacia_project::native_plugin_features::NativePluginFeatures>,
    /// Optional informational bundle-size report. Normal builds do not scan
    /// bundle bytes.
    pub size_report: Option<SizeReportOptions>,
    /// Optional managed-runtime override for supported release targets.
    pub managed_mode: Option<ManagedHostMode>,
    /// Named `[build.host.<name>]` profile selected by `--host`.
    pub host: Option<String>,
    /// Import worker for the project's assets. A product bundler that builds
    /// its own worker names it; `None` uses the one beside the running host.
    pub import_worker: Option<PathBuf>,
    /// `--import-cache-retry`: whether a failed import step that read an
    /// import cache entry clears it and imports its source again; `None`
    /// reads `[assets] import_cache_retry`.
    pub import_cache_retry: Option<acacia_project::manifest::ImportCacheRetry>,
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
    build_project_outcome(project_dir, profile, target, role, options).bundle_dir
}

/// Build the normal authored project and return a structured [`BuildReport`].
pub fn build_project_report(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
    options: BuildOptions,
) -> Result<acacia_editor_protocol::build::BuildReport, CliError> {
    let (report, result) = build_project_report_outcome(project_dir, profile, target, role, options);
    result.map(|_| report)
}

/// Build the normal authored project, returning a structured [`BuildReport`]
/// for both succeeded and failed builds alongside the bundle directory result.
pub fn build_project_report_outcome(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
    options: BuildOptions,
) -> (acacia_editor_protocol::build::BuildReport, Result<PathBuf, CliError>) {
    use acacia_editor_protocol::build::{BuildProfileId, BuildReport, BuildResultKind};
    let started = std::time::Instant::now();
    let execution = build_project_outcome(project_dir, profile, target, role, options);
    let profile_id = BuildProfileId(format!("{}-{}", target.package_token(), profile.cargo_profile()));
    let duration = started.elapsed();
    let report = match &execution.bundle_dir {
        Ok(path) => BuildReport {
            profile: profile_id,
            result: BuildResultKind::Succeeded,
            output_path: path.display().to_string(),
            duration,
            warnings: Vec::new(),
            errors: Vec::new(),
            stages: execution.stages,
            bundle_size: execution.bundle_size,
        },
        Err(error) => BuildReport {
            profile: profile_id,
            result: BuildResultKind::Failed,
            output_path: String::new(),
            duration,
            warnings: Vec::new(),
            errors: vec![error.to_string()],
            stages: execution.stages,
            bundle_size: None,
        },
    };
    (report, execution.bundle_dir)
}

struct BuildExecution {
    bundle_dir: Result<PathBuf, CliError>,
    stages: Vec<acacia_editor_protocol::build::BuildStageTiming>,
    bundle_size: Option<acacia_editor_protocol::build::BundleSizeSummary>,
}

fn build_project_outcome(
    project_dir: &Path,
    profile: BuildProfile,
    target: TargetPlatform,
    role: ImportRole,
    options: BuildOptions,
) -> BuildExecution {
    let _span = tracing::info_span!(
        target: "acacia::build",
        "build_project",
        profile = profile.cargo_profile(),
        target = target.as_str(),
    )
    .entered();
    let empty_err = |err: CliError| BuildExecution {
        bundle_dir: Err(err),
        stages: Vec::new(),
        bundle_size: None,
    };
    if role == ImportRole::Editor {
        return empty_err(CliError::Other(
            "editor import role cannot produce a player build".to_string(),
        ));
    }
    if role == ImportRole::Server && !target.supports_server_build() {
        return empty_err(CliError::Other(format!(
            "target '{}' does not support dedicated server builds",
            target.package_token()
        )));
    }

    if let Err(err) = import_lifetime::check_import_store_available(project_dir) {
        return empty_err(err);
    }

    let ctx = match role {
        ImportRole::Client => BuildContext::new_with_host(project_dir, profile, target, options.host.as_deref()),
        ImportRole::Server => BuildContext::new_server_with_host(project_dir, profile, target, options.host.as_deref()),
        ImportRole::Editor => unreachable!("editor role was rejected above"),
    };
    match ctx {
        Ok(ctx) => build_context_outcome(ctx, options),
        Err(err) => empty_err(err),
    }
}

fn build_context(ctx: BuildContext, options: BuildOptions) -> Result<PathBuf, CliError> {
    build_context_outcome(ctx, options).bundle_dir
}

fn build_context_outcome(mut ctx: BuildContext, options: BuildOptions) -> BuildExecution {
    let fail = |err: CliError| BuildExecution {
        bundle_dir: Err(err),
        stages: Vec::new(),
        bundle_size: None,
    };
    ctx.import_worker = options.import_worker.clone();
    ctx.codesign_identity = options.overrides.codesign_identity.clone();
    let managed_mode = match profile_options::apply(&mut ctx, &options) {
        Ok(mode) => mode,
        Err(err) => return fail(err),
    };
    for (key, features) in &options.native_plugin_features {
        let Some(plugin) = ctx.manifest.native_plugins.get_mut(key) else {
            return fail(CliError::Other(format!(
                "native plugin feature selection names undeclared plugin '{key}'"
            )));
        };
        if plugin.importers {
            return fail(CliError::Other(format!(
                "plugin '{key}' provides importers; select its features in acacia.toml so asset imports and runtime builds use the same graph"
            )));
        }
        let NativePluginSource::Crate { features: selected, .. } = &mut plugin.source else {
            return fail(CliError::Other(format!(
                "plugin '{key}' ships a built library, which has no features to select"
            )));
        };
        *selected = features.clone();
    }
    if let Err(err) = validate_host_build_config(&ctx, managed_mode.is_some()) {
        return fail(err);
    }
    if let Err(err) = window_config::validate_window_build_config(
        ctx.target,
        !ctx.is_server() && !ctx.host_kind().is_no_std() && ctx.engine_packages.contains("acacia-window"),
        &ctx.manifest.build.features,
    ) {
        return fail(err);
    }
    if ctx.profile == BuildProfile::Release || ctx.uses_audio_worklet() || ctx.host_kind().is_no_std() {
        let host_profile_name = ctx.host_selection.profile().map_or("std", |(name, _)| name);
        if let Err(err) = validate_release_build_config(
            &ctx,
            &release_profile::runtime_build_config(&ctx),
            ctx.uses_audio_worklet(),
            ctx.host_kind(),
            host_profile_name,
        ) {
            return fail(err);
        }
    }
    // An explicit `--managed-mode` override is only meaningful for desktop
    // release builds; reject it up front (before any build work) for web,
    // device, and dev-profile builds where the runtime is fixed. The manifest
    // `[scripting].runtime` value is deliberately NOT validated here — it keeps
    // its existing behavior of being ignored where inapplicable.
    if let Some(mode) = managed_mode {
        if let Err(err) = validate_managed_mode_override(ctx.target, ctx.profile, mode) {
            return fail(CliError::Other(err.to_string()));
        }
        ctx.managed_mode_override = Some(mode);
    }
    if let Err(err) = validate_platform_build_package(ctx.target, &ctx.engine_packages) {
        return fail(err);
    }
    if let Err(err) = validate_engine_package_target_support(ctx.target, &ctx.engine_packages, ctx.role) {
        return fail(err);
    }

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
    eprintln!("engine components ({}):", ctx.engine_packages.enabled().len());
    for component in ctx.engine_packages.enabled() {
        eprintln!("  {component}");
    }

    // Reconcile the `acacia-script-cs` package against the presence of C# sources
    // before any expensive step: a package-off build with a `.csproj` is a hard
    // error (the managed code would be silently dropped), and an enabled host with
    // no sources gets a one-time strippable hint. The other two combos are inert.
    if let Err(err) = validate_scripting_package_for_build(&ctx) {
        return fail(err);
    }

    let mut progress = BuildProgress::stderr(options.size_report.is_some());
    let mut bundle_size = None;
    let bundle_dir = (|| -> Result<PathBuf, CliError> {
        progress.run(BuildStage::ResolvePackages, || step_resolve_packages(&mut ctx))?;
        let import_service = progress.run(BuildStage::ImportAssets, || {
            reset_build_data_dir(&ctx)?;
            let import_service = project_import_service_for_build(&ctx)?;
            let imported = step_import(&ctx, &import_service)
                .and_then(|()| stale_outputs::step_reimport_undecodable_outputs(&ctx, &import_service));
            if let Err(error) = imported {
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
            let managed = run_native_steps_then_compile_scripts(&mut progress, &ctx)?;
            let shaders = progress.run(BuildStage::CompileShaders, || step_build_shader_library(&ctx))?;
            progress.run(BuildStage::BuildNativePlugins, || step_build_native_plugins(&mut ctx))?;
            progress.run(BuildStage::WriteRuntimeManifest, || step_write_runtime_manifest(&ctx))?;
            progress.run(BuildStage::StageProjectSettings, || step_copy_project_settings(&ctx))?;
            // Derive runtime capabilities from the nodes that will ship.
            let node_capabilities = progress.run(BuildStage::PackNodes, || {
                let packed = step_pack_nodes(&ctx, &import_service)?;
                particle_validation::validate_particle_emitters(&shaders.particle_effects, packed.particle_emitters())?;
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
            step_compile_runtime(&mut ctx, shaders.library_path.as_deref(), &node_capabilities)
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
            bundle_size = progress.run(BuildStage::MeasureBundle, || {
                Ok(step_size_report(&ctx, &bundle_dir, size_options))
            })?;
        }
        Ok(bundle_dir)
    })();
    BuildExecution {
        bundle_dir,
        stages: progress.into_stages(),
        bundle_size,
    }
}

fn run_native_steps_then_compile_scripts<W: std::io::Write>(
    progress: &mut BuildProgress<W>,
    ctx: &BuildContext,
) -> Result<managed::ManagedBuildOutput, CliError> {
    progress.run(BuildStage::RunNativeBuildSteps, || step_run_native_build_steps(ctx))?;
    progress.run(BuildStage::CompileScripts, || step_compile_csharp(ctx))
}

#[cfg(test)]
#[path = "tests/build/mod.rs"]
mod tests;
