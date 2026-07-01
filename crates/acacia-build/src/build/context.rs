use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    platform_build_target, ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE,
};
use acacia_project::manifest::ProjectManifest;

use crate::error::BuildError as CliError;
use crate::platform::{BuildProfile, TargetPlatform};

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

pub(super) fn validate_platform_build_package(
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
