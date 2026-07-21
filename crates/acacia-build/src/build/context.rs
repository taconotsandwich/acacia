use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    host_platform_package_id, platform_build_target, platform_build_targets,
    resolve_engine_packages, ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE,
};
use acacia_project::manifest::{GraphicsBackend, ProjectManifest};

use crate::error::BuildError as CliError;
use crate::platform::{BuildProfile, ManagedRuntimeRequest, TargetPlatform};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildRole {
    Client,
    Server,
}

impl BuildRole {
    pub fn is_server(self) -> bool {
        matches!(self, Self::Server)
    }
}

fn has_configured_platform_package(packages: &ResolvedEnginePackages) -> bool {
    packages.requested().iter().any(|package| {
        package == PLATFORM_BUILD_PACKAGE
            || platform_build_targets()
                .iter()
                .any(|target| package == target.package_id)
    })
}

pub struct BuildContext {
    pub project_dir: PathBuf,
    pub manifest: ProjectManifest,
    pub engine_packages: ResolvedEnginePackages,
    /// The one graphics backend compiled into this game target. Editors own
    /// their separate multi-backend selection policy; a player build never
    /// carries a backend set or chooses a backend at runtime.
    pub graphics_backend: GraphicsBackend,
    pub profile: BuildProfile,
    pub target: TargetPlatform,
    pub build_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub asset_dir: PathBuf,
    pub package_dirs: Vec<(String, PathBuf)>,
    /// Selects the client or dedicated-server product. The semantic project
    /// package set stays intact; the package catalog selects a headless native
    /// feature for each package so simulation data cannot disappear silently.
    pub role: BuildRole,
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
    /// Set by `step_build_native_plugins` when the single `use_static` plugin is
    /// a Rust-script plugin on a host client release build: instead of a
    /// force-loaded staticlib, it is compiled inside a CLI-generated host crate's
    /// cargo graph (see `inline_host`). `step_compile_runtime` reroutes to that
    /// path when this is `Some`, and `native_plugin_staticlibs` stays empty.
    pub(super) inline_static_plugin: Option<super::inline_host::InlineStaticPlugin>,
    /// Explicit `--managed-mode` CLI override for the managed scripting runtime.
    /// Takes precedence over `[scripting].runtime` when set (see
    /// `crate::platform::resolve_requested_runtime`); `None` falls back to the
    /// manifest value and then the resolver default. Only ever `Some` for desktop
    /// release builds — it is validated at build entry against the target and
    /// profile before it reaches the C# compile step.
    pub managed_mode_override: Option<ManagedRuntimeRequest>,
}

impl BuildContext {
    pub fn new(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
    ) -> Result<Self, CliError> {
        Self::new_for_role(project_dir, profile, target, BuildRole::Client)
    }

    pub fn new_server(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
    ) -> Result<Self, CliError> {
        Self::new_for_role(project_dir, profile, target, BuildRole::Server)
    }

    fn new_for_role(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        role: BuildRole,
    ) -> Result<Self, CliError> {
        // Resolve the project directory to an absolute path ONCE, before any path
        // is derived from it. Every downstream path (build_dir, cache_dir,
        // asset_dir) and every MSBuild property that carries the project dir is
        // then absolute. A relative `--project` (including the default ".") would
        // otherwise reach msbuild as a relative `DirectoryBuildPropsPath`, which
        // msbuild resolves against the SDK directory instead of the project: the
        // generated Directory.Build.props is silently not imported and the C#
        // compile fails with CS0246.
        let project_dir = project_dir.canonicalize().unwrap_or_else(|_| {
            std::env::current_dir()
                .map(|cwd| cwd.join(project_dir))
                .unwrap_or_else(|_| project_dir.to_path_buf())
        });
        let manifest = ProjectManifest::load(&project_dir)?;
        let engine_packages = manifest.resolve_engine_packages()?;
        let engine_packages = if TargetPlatform::detect_native_host() == Some(target)
            && !has_configured_platform_package(&engine_packages)
        {
            resolve_engine_packages(
                engine_packages
                    .requested()
                    .iter()
                    .map(String::as_str)
                    .chain(std::iter::once(host_platform_package_id())),
            )
            .map_err(acacia_project::manifest::ManifestError::from)?
        } else {
            engine_packages
        };
        let graphics_backend = manifest.graphics.backend.for_target(target.package_token());
        validate_graphics_backend(target, role, &engine_packages, graphics_backend)?;
        let mut build_dir = project_dir
            .join("build")
            .join(target.as_str())
            .join(profile.cargo_profile());
        if role.is_server() {
            build_dir.push("server");
        }
        let cache_dir = if role.is_server() {
            project_dir.join(".acacia-cache/server")
        } else {
            project_dir.join(".acacia-cache")
        };
        let asset_dir = project_dir.join("assets");

        Ok(Self {
            project_dir: project_dir.to_path_buf(),
            manifest,
            engine_packages,
            graphics_backend,
            profile,
            target,
            build_dir,
            cache_dir,
            asset_dir,
            package_dirs: Vec::new(),
            role,
            native_plugin_outputs: std::collections::HashMap::new(),
            native_plugin_staticlibs: Vec::new(),
            native_plugin_statics: Vec::new(),
            inline_static_plugin: None,
            managed_mode_override: None,
        })
    }

    pub fn product_name(&self) -> String {
        if self.is_server() {
            format!("{}Server", self.manifest.project.name)
        } else {
            self.manifest.project.name.clone()
        }
    }

    pub fn is_server(&self) -> bool {
        self.role.is_server()
    }

    pub fn linked_executable_path(&self) -> Option<PathBuf> {
        let product_name = self.product_name();
        let filename = match self.target {
            TargetPlatform::Windows => format!("{product_name}.exe"),
            TargetPlatform::Linux
            | TargetPlatform::SteamOS
            | TargetPlatform::Fedora
            | TargetPlatform::Ubuntu
            | TargetPlatform::MacOS => product_name,
            TargetPlatform::Android
            | TargetPlatform::Ios
            | TargetPlatform::IosSimulator
            | TargetPlatform::Web => return None,
        };
        Some(self.build_dir.join("linked").join(filename))
    }
}

fn validate_graphics_backend(
    target: TargetPlatform,
    role: BuildRole,
    packages: &ResolvedEnginePackages,
    backend: GraphicsBackend,
) -> Result<(), CliError> {
    if role.is_server() || !packages.contains("acacia-render") {
        return Ok(());
    }
    if backend == GraphicsBackend::Metal && target != TargetPlatform::MacOS {
        return Err(CliError::Other(format!(
            "direct Metal graphics can only be built for macOS, not '{}'",
            target.package_token()
        )));
    }
    Ok(())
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
