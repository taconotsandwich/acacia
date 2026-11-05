use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    CargoFeatureContext, EnginePackageDomain, EnginePackageKind, ResolvedEnginePackages,
    cargo_feature_entries_for_package, package_spec,
};
use acacia_project::manifest::BuildReleaseSection;

use crate::platform::{BuildProfile, TargetPlatform};

use super::{
    BuildContext, CliError,
    cargo_jobs::append_explicit_jobs,
    embedded_host::{
        EmbeddedHostCargoLayout, EmbeddedNativePlugin, HOST_CARGO_CONFIG,
        copy_workspace_cargo_lock, embedded_host_cargo_layout,
    },
    release_profile::{apply_runtime_build_config, cargo_uses_host_default_layout},
    runtime::{
        remove_runtime_build_receipt, snapshot_host_runtime_artifact, write_runtime_build_receipt,
    },
    runtime_toolchain::configure_runtime_build_env,
    workspace_root,
};

#[path = "no_std_host/render.rs"]
mod render;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NoStdHostShape {
    DesktopShell,
    BareStaticlib,
}

impl NoStdHostShape {
    pub(super) fn for_target(target: TargetPlatform) -> Option<Self> {
        match target {
            TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::MacOS => Some(Self::DesktopShell),
            TargetPlatform::Bare => Some(Self::BareStaticlib),
            TargetPlatform::Windows
            | TargetPlatform::Android
            | TargetPlatform::Ios
            | TargetPlatform::IosSimulator
            | TargetPlatform::Web => None,
        }
    }

    fn cargo_feature(self) -> &'static str {
        match self {
            Self::DesktopShell => "desktop",
            Self::BareStaticlib => "bare",
        }
    }
}

pub(super) fn should_note_desktop_heap_bytes(
    shape: NoStdHostShape,
    heap_bytes: Option<u64>,
) -> bool {
    shape == NoStdHostShape::DesktopShell && heap_bytes.is_some()
}

#[derive(Clone, Debug)]
pub(super) struct NoStdHostSpec {
    pub(super) shape: NoStdHostShape,
    pub(super) plugins: Vec<EmbeddedNativePlugin>,
    pub(super) acacia_boot_dir: PathBuf,
    pub(super) triple: String,
    pub(super) release: BuildReleaseSection,
    pub(super) heap_bytes: u64,
    pub(super) features: Vec<String>,
}

pub(super) fn no_std_host_cargo_features(
    packages: &ResolvedEnginePackages,
    shape: NoStdHostShape,
    host_profile_name: &str,
) -> Result<Vec<String>, CliError> {
    let mut features = BTreeSet::new();
    features.insert("tracing-max-off".to_string());
    features.insert(shape.cargo_feature().to_string());

    for package in packages.enabled() {
        let spec = package_spec(package).expect("resolved engine packages come from the catalog");
        let allowed_without_features = spec.kind == EnginePackageKind::Required
            || matches!(
                spec.domain,
                EnginePackageDomain::Core
                    | EnginePackageDomain::BuildFoundation
                    | EnginePackageDomain::Platform
            )
            || package == "acacia-script-rs";
        if allowed_without_features {
            continue;
        }

        let entries = cargo_feature_entries_for_package(CargoFeatureContext::Runtime, package);
        let mut mapped_dimension = false;
        for dimension in ["dimension-2d", "dimension-3d"] {
            if entries.contains(&dimension) {
                features.insert(dimension.to_string());
                mapped_dimension = true;
            }
        }
        if mapped_dimension {
            continue;
        }

        let enabled_by = if packages
            .requested()
            .iter()
            .any(|requested| requested == package)
        {
            String::new()
        } else {
            let roots = packages
                .requested_roots_for(package)
                .into_iter()
                .map(|root| format!("'{root}'"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(" (enabled by {roots} in [engine.packages])")
        };
        return Err(CliError::Other(format!(
            "host profile '{host_profile_name}' is no-std and cannot link engine package '{package}'{enabled_by}; no_std hosts ship nodes, settings and Rust scripts only"
        )));
    }

    Ok(features.into_iter().collect())
}

pub(super) fn compile_no_std_host(ctx: &mut BuildContext) -> Result<PathBuf, CliError> {
    let shape = NoStdHostShape::for_target(ctx.target).ok_or_else(|| {
        CliError::Other(format!(
            "no no_std host renderer exists for '{}'",
            ctx.target.package_token()
        ))
    })?;
    let (profile_name, profile) = ctx
        .host_selection
        .profile()
        .expect("a no_std build always selects a named host profile");
    if should_note_desktop_heap_bytes(shape, profile.heap_bytes) {
        eprintln!(
            "note: heap_bytes sizes the bare-metal arena; the desktop shell uses the system allocator"
        );
    }
    let features = no_std_host_cargo_features(&ctx.engine_packages, shape, profile_name)?;
    let pinned_triple = profile_pinned_triple(ctx.target, profile.target.as_deref());
    let triple = ctx.rust_target().to_string();
    let spec = NoStdHostSpec {
        shape,
        plugins: ctx.host_plugins.clone(),
        acacia_boot_dir: workspace_root().join("crates/acacia-boot"),
        triple: triple.clone(),
        release: ctx.manifest.build.release.clone(),
        heap_bytes: profile.heap_bytes_or_default(),
        features,
    };

    eprintln!("  target: {triple} (no_std)");
    let host_dir = ctx.build_dir.join("runtime-host");
    generate_no_std_host_crate(&spec, &host_dir)?;
    super::cargo_graph::validate_generated_host_graph(ctx, &host_dir.join("Cargo.toml")).map_err(
        |error| match spec.plugins.first() {
            Some(plugin) => {
                super::native_plugins::explain_engine_checkout(&plugin.crate_dir, error)
            }
            None => error,
        },
    )?;

    let profile_dir = if ctx.profile.cargo_profile() == "dev" {
        "debug"
    } else {
        ctx.profile.cargo_profile()
    };
    let host_target_dir =
        super::runtime_cache::engine_source_cache(&host_dir.join("target"), &workspace_root())?;
    let EmbeddedHostCargoLayout {
        cargo_artifact_dir,
        target_args,
    } = embedded_host_cargo_layout(
        &host_target_dir,
        &triple,
        profile_dir,
        cargo_uses_host_default_layout(
            pinned_triple.is_none(),
            ctx.profile,
            &ctx.manifest.build.release,
        ),
    );

    remove_runtime_build_receipt(&ctx.build_dir)?;
    let mut command = host_command(
        ctx,
        &workspace_root(),
        &host_dir,
        &host_target_dir,
        shape,
        pinned_triple.is_some(),
        target_args,
    )?;

    let status = command.status().map_err(|error| {
        CliError::Other(format!("failed to run no_std host cargo build: {error}"))
    })?;
    if !status.success() {
        let error = CliError::Other(format!("no_std host cargo build failed ({status})"));
        return Err(match spec.plugins.first() {
            Some(plugin) => {
                super::native_plugins::explain_engine_checkout(&plugin.crate_dir, error)
            }
            None => error,
        });
    }

    let snapshot_dir = ctx.build_dir.join("runtime");
    match shape {
        NoStdHostShape::DesktopShell => {
            snapshot_host_runtime_artifact(ctx.target, &cargo_artifact_dir, &snapshot_dir)?;
        }
        NoStdHostShape::BareStaticlib => {
            snapshot_bare_host_artifacts(&cargo_artifact_dir, &snapshot_dir)?;
        }
    }
    let cargo_features = (!spec.features.is_empty()).then(|| spec.features.join(","));
    write_runtime_build_receipt(
        ctx,
        "acacia-runtime-host",
        "build",
        cargo_features.as_deref(),
    )?;
    eprintln!("  runtime compiled to {}", snapshot_dir.display());
    Ok(snapshot_dir)
}

fn profile_pinned_triple(target: TargetPlatform, profile_target: Option<&str>) -> Option<&str> {
    (target == TargetPlatform::Bare)
        .then_some(profile_target)
        .flatten()
}

fn generate_no_std_host_crate(spec: &NoStdHostSpec, host_dir: &Path) -> Result<(), CliError> {
    let src_dir = host_dir.join("src");
    std::fs::create_dir_all(&src_dir)?;
    let obsolete_build_script = host_dir.join("build.rs");
    if obsolete_build_script.exists() {
        std::fs::remove_file(obsolete_build_script)?;
    }
    let cargo_config_dir = host_dir.join(".cargo");
    std::fs::create_dir_all(&cargo_config_dir)?;
    std::fs::write(host_dir.join("Cargo.toml"), render::cargo_toml(spec))?;
    match spec.shape {
        NoStdHostShape::DesktopShell => {
            let obsolete_lib = src_dir.join("lib.rs");
            if obsolete_lib.exists() {
                std::fs::remove_file(obsolete_lib)?;
            }
            let obsolete_bins = src_dir.join("bin");
            if obsolete_bins.is_dir() {
                std::fs::remove_dir_all(obsolete_bins)?;
            }
            std::fs::write(src_dir.join("main.rs"), render::main_rs(&spec.plugins))?;
        }
        NoStdHostShape::BareStaticlib => {
            let obsolete_main = src_dir.join("main.rs");
            if obsolete_main.exists() {
                std::fs::remove_file(obsolete_main)?;
            }
            let bin_dir = src_dir.join("bin");
            std::fs::create_dir_all(&bin_dir)?;
            std::fs::write(src_dir.join("lib.rs"), render::lib_rs(spec))?;
            std::fs::write(
                bin_dir.join("acacia-runtime-linkcheck.rs"),
                render::linkcheck_rs(),
            )?;
        }
    }
    std::fs::write(cargo_config_dir.join("config.toml"), HOST_CARGO_CONFIG)?;
    copy_workspace_cargo_lock(host_dir)?;
    Ok(())
}

fn snapshot_bare_host_artifacts(
    cargo_artifact_dir: &Path,
    snapshot_dir: &Path,
) -> Result<(), CliError> {
    let artifacts = ["libacacia_host.a", "acacia-runtime-linkcheck"];
    for artifact in artifacts {
        let source = cargo_artifact_dir.join(artifact);
        if !source.is_file() {
            return Err(CliError::Other(format!(
                "bare host artifact not found at {}",
                source.display()
            )));
        }
    }
    std::fs::create_dir_all(snapshot_dir)?;
    for artifact in artifacts {
        std::fs::copy(
            cargo_artifact_dir.join(artifact),
            snapshot_dir.join(artifact),
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/build/no_std_host/mod.rs"]
mod tests;

fn host_command(
    ctx: &BuildContext,
    engine_root: &Path,
    host_dir: &Path,
    host_target_dir: &Path,
    shape: NoStdHostShape,
    pinned_triple: bool,
    target_args: Option<[&str; 2]>,
) -> Result<std::process::Command, CliError> {
    let triple = ctx.rust_target();
    let mut command = std::process::Command::new("cargo");
    acacia_engine_identity::capture::configure(&mut command, &ctx.engine_identity)
        .map_err(CliError::Other)?;
    command
        .arg("build")
        .arg("--locked")
        .arg("--manifest-path")
        .arg(host_dir.join("Cargo.toml"))
        .arg("--profile")
        .arg(ctx.profile.cargo_profile())
        .arg("--target-dir")
        .arg(host_target_dir);
    if shape == NoStdHostShape::DesktopShell {
        command.arg("--bin").arg("acacia-runtime");
    }
    if let Some(target_args) = target_args {
        command.args(target_args);
    } else {
        command.env_remove("CARGO_BUILD_TARGET");
    }
    append_explicit_jobs(&mut command);
    if shape == NoStdHostShape::DesktopShell {
        let cargo_target = if pinned_triple {
            ctx.target
        } else {
            TargetPlatform::detect_host()
        };
        configure_runtime_build_env(cargo_target, triple, &mut command)?;
    }
    apply_runtime_build_config(ctx, &mut command);
    if ctx.profile == BuildProfile::Release {
        super::release_paths::apply(&ctx.project_dir, &ctx.resolved_target.triple, &mut command);
    }

    acacia_engine_identity::toolchain::configure(&mut command, engine_root)
        .map_err(CliError::Other)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/build/no_std_host/toolchain.rs"]
mod toolchain_tests;
