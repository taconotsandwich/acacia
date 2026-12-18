use std::path::{Path, PathBuf};

use acacia_asset::{ImportRole, ImportTarget, TextureFormatOverride};
use acacia_engine_packages::{
    PLATFORM_BUILD_PACKAGE, ResolvedEnginePackages, host_platform_package_id, platform_build_target,
    platform_build_targets, resolve_engine_packages,
};
use acacia_project::manifest::{BuildHostKind, BuildHostProfile, HostSelection, ImportCacheRetry, ProjectManifest};

use super::runtime::runtime_engine_package_ids_for_build;
use crate::error::BuildError;
use crate::platform::{BuildProfile, ManagedHostMode, ResolvedBuildTarget, TargetPlatform};

fn has_configured_platform_package(packages: &ResolvedEnginePackages) -> bool {
    packages.requested().iter().any(|package| {
        package == PLATFORM_BUILD_PACKAGE
            || platform_build_targets()
                .iter()
                .any(|target| package == target.package_id)
    })
}

pub struct BuildContext {
    pub(super) test_host: Option<TestBuildHost>,
    pub process_deadline: Option<std::time::Instant>,
    pub process_cancellation: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub import_worker: Option<PathBuf>,
    /// Whether a failed import step that read an import cache entry clears
    /// it and imports its source again; `None` reads `[assets]
    /// import_cache_retry`.
    pub import_cache_retry: Option<ImportCacheRetry>,
    /// The identity macOS bundles are signed with; `None` looks one up.
    pub codesign_identity: Option<String>,
    pub engine_identity: acacia_engine_identity::EngineBuildIdentity,
    /// The engine source the build compiles against
    /// (`acacia_paths::engine_source_root`), resolved with its identity.
    pub(super) engine_source_root: PathBuf,
    /// Where builds of that source write (`acacia_paths::engine_output_root`).
    pub(super) engine_output_root: PathBuf,
    pub project_dir: PathBuf,
    pub manifest: ProjectManifest,
    pub engine_packages: ResolvedEnginePackages,
    pub profile: BuildProfile,
    pub target: TargetPlatform,
    pub host_selection: OwnedHostSelection,
    pub resolved_target: ResolvedBuildTarget,
    pub build_dir: PathBuf,
    /// Where the finished bundle goes; `None` is the build directory's
    /// `bundle/`.
    pub bundle_dir: Option<PathBuf>,
    pub cache_dir: PathBuf,
    pub asset_dir: PathBuf,
    pub package_dirs: Vec<(String, PathBuf)>,
    /// Selects the client or dedicated-server product. The semantic project
    /// package set stays intact; the package catalog selects a headless native
    /// feature for each package so simulation data cannot disappear silently.
    pub role: ImportRole,
    /// The enabled engine packages whose runtime code ships in this role's
    /// product, in `engine_packages` order. Every step asks whether a package
    /// is live in the product here (`runtime_includes`), so the catalog's
    /// per-role features answer it in one place.
    pub(super) runtime_packages: Vec<String>,
    /// Output paths (data-dir-relative) for native plugin dylibs produced
    /// by `step_build_native_plugins`, keyed by manifest plugin name. Copied
    /// into `RuntimeManifest::native_plugins` by `step_write_runtime_manifest`.
    pub native_plugin_outputs: std::collections::HashMap<String, String>,
    /// Output paths (data-dir-relative) of the canonical script manifest
    /// documents the script-bearing dev/editor plugins published, keyed by
    /// manifest plugin name. Written beside the plugin snapshot they describe by
    /// `step_build_native_plugins`, so a consumer can read a plugin's scripts
    /// without loading the plugin.
    pub native_plugin_script_manifests: std::collections::HashMap<String, String>,
    /// Release plugin names embedded into the generated host cargo graph and
    /// registered with the scripting resolver under `@main`.
    pub embedded_native_plugins: Vec<String>,
    /// The one release native plugin compiled in the generated host graph.
    /// Dev/editor plugins are represented only by `native_plugin_outputs`.
    pub(super) host_plugins: Vec<super::embedded_host::EmbeddedNativePlugin>,
    /// Immutable authored-reference metadata produced by the selected native
    /// Rust-script plugins before node packing. Managed metadata is merged into
    /// a local copy at the pack boundary, so every language uses the same
    /// remapper and duplicate ownership is a hard build error.
    pub(super) script_reference_fields: acacia_script_fields::ScriptReferenceFieldRegistry,
    pub(super) native_zone_schemas: Vec<acacia_script_manifest::ZoneSchemaJson>,
    pub(super) managed_zone_schema_manifest: Option<PathBuf>,
    /// Explicit `--managed-mode` CLI override for the managed scripting runtime.
    /// Takes precedence over `[scripting].runtime` when set (see
    /// `crate::platform::resolve_requested_runtime`); `None` falls back to the
    /// manifest value and then the resolver default. Only ever `Some` for desktop
    /// release builds — it is validated at build entry against the target and
    /// profile before it reaches the C# compile step.
    pub managed_mode_override: Option<ManagedHostMode>,
    /// The runtime settings files this build lists, stages and validates,
    /// selected on first use.
    pub(super) project_settings: std::sync::OnceLock<super::runtime_manifest::ProjectSettingsSelection>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TestBuildHost {
    App,
    Player,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnedHostSelection {
    Std,
    Profile(String, BuildHostProfile),
}

impl OwnedHostSelection {
    fn from_borrowed(selection: HostSelection<'_>) -> Self {
        match selection {
            HostSelection::Std => Self::Std,
            HostSelection::Profile(name, profile) => Self::Profile(name.to_string(), profile.clone()),
        }
    }

    pub fn profile(&self) -> Option<(&str, &BuildHostProfile)> {
        match self {
            Self::Std => None,
            Self::Profile(name, profile) => Some((name, profile)),
        }
    }
}

impl BuildContext {
    pub fn new(project_dir: &Path, profile: BuildProfile, target: TargetPlatform) -> Result<Self, BuildError> {
        Self::new_with_host(project_dir, profile, target, None)
    }

    pub fn new_with_host(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        host: Option<&str>,
    ) -> Result<Self, BuildError> {
        Self::new_for_role(project_dir, profile, target, ImportRole::Client, host)
    }

    pub fn new_server(project_dir: &Path, profile: BuildProfile, target: TargetPlatform) -> Result<Self, BuildError> {
        Self::new_server_with_host(project_dir, profile, target, None)
    }

    pub fn new_server_with_host(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        host: Option<&str>,
    ) -> Result<Self, BuildError> {
        Self::new_for_role(project_dir, profile, target, ImportRole::Server, host)
    }

    fn new_for_role(
        project_dir: &Path,
        profile: BuildProfile,
        target: TargetPlatform,
        role: ImportRole,
        host: Option<&str>,
    ) -> Result<Self, BuildError> {
        // Resolve the project directory to an absolute path ONCE, before any path
        // is derived from it. Every downstream path (build_dir, cache_dir,
        // asset_dir) and every MSBuild property that carries a project path is
        // then absolute.
        // Native build tools also consume these paths. Keep ordinary Windows
        // paths rather than the verbatim prefix returned by std::canonicalize,
        // which tools such as MSVC and NASM do not consistently accept.
        let project_dir = dunce::canonicalize(project_dir).unwrap_or_else(|_| {
            std::env::current_dir()
                .map(|cwd| cwd.join(project_dir))
                .unwrap_or_else(|_| project_dir.to_path_buf())
        });
        let mut manifest = ProjectManifest::load(&project_dir)?;
        if role == ImportRole::Server
            && let Some(startup) = manifest.build.server_startup_world.clone()
        {
            super::runtime_manifest::validated_startup_world_path(&startup)?;
            manifest.build.startup_world = Some(startup);
        }
        let selection = manifest.build.host.select(host)?;
        let resolved_target = ResolvedBuildTarget::resolve(target, &selection)?;
        let host_selection = OwnedHostSelection::from_borrowed(selection);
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
        super::node_validation::validate_compiled_build_packages(engine_packages.enabled().iter().map(String::as_str))?;
        let runtime_packages = runtime_engine_package_ids_for_build(&engine_packages, role);
        let mut build_dir = if target == TargetPlatform::Bare {
            let (profile_name, _) = host_selection
                .profile()
                .expect("a resolved bare target always has a selected host profile");
            project_dir.join("builds").join("bare").join(profile_name)
        } else {
            project_dir
                .join("builds")
                .join(target.as_str())
                .join(profile.cargo_profile())
        };
        if role == ImportRole::Server {
            build_dir.push("server");
        }
        let cache_dir = if role == ImportRole::Server {
            acacia_paths::project_cache_dir(&project_dir).join("server")
        } else {
            acacia_paths::project_cache_dir(&project_dir)
        };
        let asset_dir = project_dir.join("assets");
        let engine_source_root = acacia_paths::engine_source_root();
        let engine_identity = acacia_engine_identity::capture::from_source(&engine_source_root)?;
        let engine_output_root = acacia_paths::engine_output_root(&engine_source_root)?;

        Ok(Self {
            test_host: None,
            process_deadline: None,
            process_cancellation: None,
            import_worker: None,
            import_cache_retry: None,
            codesign_identity: None,
            engine_identity,
            engine_source_root,
            engine_output_root,
            project_dir: project_dir.to_path_buf(),
            manifest,
            engine_packages,
            profile,
            target,
            host_selection,
            resolved_target,
            build_dir,
            bundle_dir: None,
            cache_dir,
            asset_dir,
            package_dirs: Vec::new(),
            role,
            runtime_packages,
            native_plugin_outputs: std::collections::HashMap::new(),
            native_plugin_script_manifests: std::collections::HashMap::new(),
            embedded_native_plugins: Vec::new(),
            host_plugins: Vec::new(),
            script_reference_fields: acacia_script_fields::ScriptReferenceFieldRegistry::new(),
            native_zone_schemas: Vec::new(),
            managed_zone_schema_manifest: None,
            managed_mode_override: None,
            project_settings: std::sync::OnceLock::new(),
        })
    }

    pub fn dotnet_control(&self) -> acacia_scripting_build::DotnetSdkControl {
        acacia_scripting_build::DotnetSdkControl {
            deadline: self.process_deadline,
            cancellation: self.process_cancellation.clone(),
        }
    }

    pub fn product_name(&self) -> String {
        if self.is_server() {
            format!("{}Server", self.manifest.project.name)
        } else {
            self.manifest.project.name.clone()
        }
    }

    pub(super) fn run_command(
        &self,
        command: &mut std::process::Command,
        description: &str,
    ) -> Result<std::process::Output, BuildError> {
        // Compiler servers must remain owned by this invocation so canceling a
        // build cannot leave a daemon outside its bounded process lifetime.
        command
            .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
            .env("MSBUILDDISABLENODEREUSE", "1")
            .env("UseSharedCompilation", "false");
        acacia_process_supervisor::run_captured(command, description, self.process_deadline, &|| self.is_canceled())
            .map_err(Into::into)
    }

    pub(super) fn is_canceled(&self) -> bool {
        self.process_cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    }

    pub fn is_server(&self) -> bool {
        self.role == ImportRole::Server
    }

    /// Whether `package` is enabled and its runtime code ships in this role's
    /// product.
    pub(super) fn runtime_includes(&self, package: &str) -> bool {
        self.runtime_packages.iter().any(|included| included == package)
    }

    pub(super) fn uses_audio_worklet(&self) -> bool {
        self.target == TargetPlatform::Web
            && self.manifest.build.features.audio_web_worklet
            && self.runtime_includes("acacia-audio")
    }

    pub(super) fn runtime_cargo_profile(&self) -> &'static str {
        match (self.profile, self.target) {
            (BuildProfile::Release, TargetPlatform::Web) => "web-release",
            _ => self.profile.cargo_profile(),
        }
    }

    pub fn rust_target(&self) -> &str {
        &self.resolved_target.triple
    }

    pub fn architecture(&self) -> &str {
        &self.resolved_target.architecture
    }

    pub fn host_kind(&self) -> BuildHostKind {
        self.host_selection
            .profile()
            .map_or(BuildHostKind::Std, |(_, profile)| profile.kind)
    }

    pub fn import_target(&self) -> Result<ImportTarget, BuildError> {
        if self.target == TargetPlatform::Bare {
            return ImportTarget::new(
                "bare",
                self.architecture(),
                self.role,
                TextureFormatOverride::Original,
                4_096,
            )
            .map_err(Into::into);
        }
        ImportTarget::standard(self.target.package_token(), self.role).map_err(Into::into)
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
            | TargetPlatform::Web
            | TargetPlatform::Bare => return None,
        };
        Some(self.build_dir.join("linked").join(filename))
    }
}

pub(super) fn validate_platform_build_package(
    target: TargetPlatform,
    packages: &ResolvedEnginePackages,
) -> Result<(), BuildError> {
    let Some(platform_target) = platform_build_target(target.package_token()) else {
        return Ok(());
    };
    if !packages.contains(PLATFORM_BUILD_PACKAGE) {
        return Err(crate::error::HostBuildError::TargetRequiresEnginePackage {
            target: platform_target.token,
            package: PLATFORM_BUILD_PACKAGE,
        }
        .into());
    }
    if !packages.contains(platform_target.package_id) {
        return Err(crate::error::HostBuildError::TargetRequiresEnginePackage {
            target: platform_target.token,
            package: platform_target.package_id,
        }
        .into());
    }
    Ok(())
}

/// Refuses a target the product's runtime packages cannot compile for;
/// `runtime_packages` is the role's set (`BuildContext::runtime_packages`).
pub(super) fn validate_engine_package_target_support(
    target: TargetPlatform,
    runtime_packages: &[String],
) -> Result<(), BuildError> {
    if !runtime_packages.iter().any(|package| package == "acacia-video") || target.is_native_host() {
        return Ok(());
    }
    // Measured rather than assumed, and the two cases have different fixes.
    //
    // The web one is the engine's: `re_rav1d`, the AV1 decoder every player
    // carries, does not compile for wasm32 at all -- it imports
    // `libc::ptrdiff_t`, `intptr_t`, and `uintptr_t`, and `libc` defines none
    // of the three there. No host produces that build today, so this is not a
    // gap a runner could fill.
    //
    // Every other non-native target fails earlier and elsewhere: in the
    // decoder's build script, which assembles its sources through `cc` and so
    // wants a C toolchain for the target. That is a build-host gap rather than
    // an engine one, and it is why the sentence stops at "unproven" rather than
    // claiming the target cannot work.
    let detail = if target == TargetPlatform::Web {
        "its AV1 decoder does not compile for wasm32"
    } else {
        "no non-native build is proven, and the decoder assembles through a C toolchain for the target"
    };
    Err(crate::error::HostBuildError::VideoUnsupportedTarget {
        target: target.package_token(),
        detail,
    }
    .into())
}
