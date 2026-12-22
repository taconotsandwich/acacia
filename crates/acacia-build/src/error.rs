pub mod assets;
pub mod content_groups;
pub mod host;
pub mod managed;
pub mod mobile;
pub mod shaders;
pub mod web;
pub mod zones;

pub use assets::{AssetBuildError, StaleOutputDecodeError};
pub use content_groups::ContentGroupBuildError;
pub use host::HostBuildError;
pub use managed::ManagedBuildError;
pub use mobile::MobileBundleError;
pub use shaders::{CompiledShaderFailure, ShaderBuildError};
pub use web::{WasmInspectError, WebBuildError};
pub use zones::ZoneBuildError;

use crate::platform::PlatformError;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error(transparent)]
    Toolchain(#[from] acacia_project::toolchain::ToolchainError),

    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),

    #[error(transparent)]
    Paths(#[from] acacia_paths::AcaciaPathError),

    #[error(transparent)]
    DotnetSdk(acacia_scripting_build::DotnetSdkError),

    #[error(transparent)]
    Manifest(Box<acacia_project::manifest::ManifestError>),

    #[error(transparent)]
    Platform(#[from] PlatformError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(Box<acacia_import::ImportFailure>),

    #[error(transparent)]
    AssetRegistry(Box<acacia_asset::AssetRegistryError>),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    ContentImage(#[from] acacia_loader::ContentImageError),

    #[error(transparent)]
    Binary(#[from] acacia_binary::BinaryError),

    #[error(transparent)]
    NativeAot(acacia_scripting_build::NativeAotError),

    #[error(transparent)]
    DotnetOutput(acacia_scripting_build::DotnetOutputError),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error("target 'bare' has no host build")]
    BareHostUnsupported,

    #[error(
        "target 'bare' requires a [build.host.<name>] profile with target = \"<bare triple>\" \
         (for example \"aarch64-unknown-none\"), selected with --host or [build.host] default"
    )]
    BareProfileRequired,

    #[error(
        "[build.host.{profile}].target \"{triple}\" is not a bare-metal triple \
         (expected an OS component of \"none\", like \"aarch64-unknown-none\")"
    )]
    NonBareMetalTriple { profile: String, triple: String },

    #[error("bare requires a no-std host profile")]
    BareRequiresNoStdProfile,

    #[error(
        "host profile '{profile}' is no-std and supports the macos, linux and bare targets; \
         '{target}' needs a std host"
    )]
    NoStdTargetRequiresStd { profile: String, target: String },

    #[error("no_std hosts cannot be servers; use --host std for a dedicated server build")]
    NoStdServer,

    #[error("--managed-mode is not supported by no_std hosts; use --host std to select a managed runtime")]
    NoStdManagedMode,

    #[error("no native desktop host is available to inspect a no_std Rust-script plugin")]
    NoStdMetadataHostUnavailable,

    #[error("content image runtime manifest not found at {}", path.display())]
    ContentImageRuntimeMissing { path: std::path::PathBuf },

    #[error("generated no_std host graph contains forbidden std widening: {finding}")]
    GeneratedNoStdHostGraphStdWidening { finding: String },

    #[error("[build.host.{profile}].heap_bytes must be greater than zero")]
    ZeroHostHeap { profile: String },

    #[error("{0}")]
    EngineSource(#[source] Box<acacia_project::native_plugins::EngineSourceError>),

    #[error("{0}")]
    PlayImage(#[source] Box<acacia_project::native_plugins::play_image::PlayImageBuildError>),

    #[error("{0}")]
    NativePlugin(#[source] Box<acacia_project::native_plugins::NativePluginError>),

    #[error("{0}")]
    NativeBuild(#[source] Box<acacia_project::native_build::NativeBuildError>),

    #[cfg(feature = "acacia-rendering")]
    #[error("{0}")]
    ShaderLibrary(#[source] Box<acacia_shader_aot::ShaderLibraryBuildError>),

    #[cfg(feature = "acacia-rendering")]
    #[error("{0}")]
    ProjectRenderer(#[source] Box<acacia_render::config::ProjectRendererCompileError>),

    #[cfg(feature = "acacia-persistence")]
    #[error("{0}")]
    Persistence(#[from] acacia_core::PersistenceError),

    #[error("{0}")]
    Capture(#[source] Box<acacia_engine_identity::capture::CaptureError>),

    #[error(transparent)]
    EngineToolchain(Box<acacia_engine_identity::toolchain::ToolchainError>),

    #[error(transparent)]
    CargoWorkspace(Box<acacia_project::cargo_workspace::ProjectWorkspaceError>),

    #[error(transparent)]
    HostProfileSelect(#[from] acacia_project::manifest::HostProfileSelectError),

    #[error("{0}")]
    Project(#[source] Box<acacia_project::scaffold::ProjectError>),

    #[error(transparent)]
    EntryProject(#[from] acacia_project::scaffold::EntryProjectError),

    #[error("{0}")]
    Pkg(#[source] Box<acacia_pkg::error::PkgError>),

    #[error(transparent)]
    AudioBusConfig(Box<acacia_bindgen::audio_bus_gen::AudioBusGenError>),

    #[error("failed to load Acacia API model: {0}")]
    ApiModel(#[source] Box<acacia_bindgen::LoadError>),

    #[error(transparent)]
    ScriptReferenceField(#[from] acacia_script_host::registry::ScriptReferenceFieldError),

    #[error("{0}")]
    Assets(#[source] Box<AssetBuildError>),

    #[error("{0}")]
    ContentGroups(#[source] Box<ContentGroupBuildError>),

    #[error("{0}")]
    Zones(#[source] Box<ZoneBuildError>),

    #[error("{0}")]
    Shaders(#[source] Box<ShaderBuildError>),

    #[error("{0}")]
    ManagedBuild(#[source] Box<ManagedBuildError>),

    #[error("{0}")]
    Host(#[source] Box<HostBuildError>),

    #[error("{0}")]
    Web(#[source] Box<WebBuildError>),

    #[error("{0}")]
    Mobile(#[source] Box<MobileBundleError>),

    #[error("{primary}; importer shutdown: {cleanup}")]
    ImportShutdown {
        #[source]
        primary: Box<BuildError>,
        cleanup: Box<BuildError>,
    },

    #[error(
        "{source}\n\n{} resolves engine crates from {} {}, but this acacia CLI was built \
         from {}. Every acacia checkout publishes the same engine package names and versions, so \
         cargo sees two copies of every engine crate as soon as two of them meet in one build graph. \
         Point every acacia path dependency in that manifest at {}, or rebuild and reinstall the \
         CLI from the checkout the plugin uses.",
        manifest.display(),
        if foreign.len() == 1 {
            "the acacia checkout"
        } else {
            "the acacia checkouts"
        },
        format_paths(foreign),
        cli_checkout.display(),
        cli_checkout.display(),
    )]
    EngineCheckoutMismatch {
        #[source]
        source: Box<BuildError>,
        manifest: std::path::PathBuf,
        foreign: Vec<std::path::PathBuf>,
        cli_checkout: std::path::PathBuf,
    },
}

impl BuildError {
    /// Whether the build ended because its caller canceled it. A cancel that
    /// left processes behind is a failure, so that its error is reported.
    pub(crate) fn is_canceled(&self) -> bool {
        matches!(
            self,
            Self::Process(error)
                if error.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled && error.cleanup_complete
        )
    }
}

fn format_paths(paths: &[std::path::PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

impl From<acacia_scripting_build::DotnetSdkError> for BuildError {
    fn from(error: acacia_scripting_build::DotnetSdkError) -> Self {
        match error {
            acacia_scripting_build::DotnetSdkError::Process(error) => Self::Process(error),
            other => Self::DotnetSdk(other),
        }
    }
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;

impl From<acacia_scripting_build::DotnetOutputError> for BuildError {
    fn from(error: acacia_scripting_build::DotnetOutputError) -> Self {
        match error {
            acacia_scripting_build::DotnetOutputError::Process(error) => Self::Process(error),
            other => Self::DotnetOutput(other),
        }
    }
}

impl From<acacia_scripting_build::NativeAotError> for BuildError {
    fn from(error: acacia_scripting_build::NativeAotError) -> Self {
        match error {
            acacia_scripting_build::NativeAotError::Process(error) => Self::Process(error),
            acacia_scripting_build::NativeAotError::DotnetSdk(error) => error.into(),
            acacia_scripting_build::NativeAotError::Output(error) => error.into(),
            other => Self::NativeAot(other),
        }
    }
}

impl From<acacia_project::native_plugins::play_image::PlayImageBuildError> for BuildError {
    fn from(error: acacia_project::native_plugins::play_image::PlayImageBuildError) -> Self {
        use acacia_project::native_plugins::play_image::PlayImageBuildError;
        match error {
            PlayImageBuildError::Process(error) => Self::Process(error),
            PlayImageBuildError::EngineSource(error) => Self::EngineSource(error),
            other => Self::PlayImage(Box::new(other)),
        }
    }
}

impl From<acacia_project::native_plugins::NativePluginError> for BuildError {
    fn from(error: acacia_project::native_plugins::NativePluginError) -> Self {
        match error {
            acacia_project::native_plugins::NativePluginError::Process(error) => Self::Process(error),
            other => Self::NativePlugin(Box::new(other)),
        }
    }
}

impl From<acacia_project::native_build::NativeBuildError> for BuildError {
    fn from(error: acacia_project::native_build::NativeBuildError) -> Self {
        match error {
            acacia_project::native_build::NativeBuildError::Process(error) => Self::Process(error),
            other => Self::NativeBuild(Box::new(other)),
        }
    }
}

impl From<acacia_import::ImportFailure> for BuildError {
    fn from(error: acacia_import::ImportFailure) -> Self {
        match error.into_process() {
            Ok(error) => Self::Process(error),
            Err(error) => Self::Import(Box::new(error)),
        }
    }
}

#[cfg(feature = "acacia-rendering")]
impl From<acacia_shader_aot::ShaderLibraryBuildError> for BuildError {
    fn from(error: acacia_shader_aot::ShaderLibraryBuildError) -> Self {
        match error {
            acacia_shader_aot::ShaderLibraryBuildError::Process(error) => Self::Process(error),
            other => Self::ShaderLibrary(Box::new(other)),
        }
    }
}

#[cfg(feature = "acacia-rendering")]
impl From<acacia_render::config::ProjectRendererCompileError> for BuildError {
    fn from(error: acacia_render::config::ProjectRendererCompileError) -> Self {
        Self::ProjectRenderer(Box::new(error))
    }
}

impl From<acacia_engine_identity::capture::CaptureError> for BuildError {
    fn from(error: acacia_engine_identity::capture::CaptureError) -> Self {
        Self::Capture(Box::new(error))
    }
}

impl From<acacia_project::scaffold::ProjectError> for BuildError {
    fn from(error: acacia_project::scaffold::ProjectError) -> Self {
        Self::Project(Box::new(error))
    }
}

impl From<acacia_pkg::error::PkgError> for BuildError {
    fn from(error: acacia_pkg::error::PkgError) -> Self {
        match error {
            acacia_pkg::error::PkgError::Process(error) => Self::Process(error),
            other => Self::Pkg(Box::new(other)),
        }
    }
}

impl From<acacia_bindgen::LoadError> for BuildError {
    fn from(error: acacia_bindgen::LoadError) -> Self {
        Self::ApiModel(Box::new(error))
    }
}

impl From<AssetBuildError> for BuildError {
    fn from(error: AssetBuildError) -> Self {
        Self::Assets(Box::new(error))
    }
}

impl From<ContentGroupBuildError> for BuildError {
    fn from(error: ContentGroupBuildError) -> Self {
        Self::ContentGroups(Box::new(error))
    }
}

impl From<ZoneBuildError> for BuildError {
    fn from(error: ZoneBuildError) -> Self {
        Self::Zones(Box::new(error))
    }
}

impl From<ShaderBuildError> for BuildError {
    fn from(error: ShaderBuildError) -> Self {
        Self::Shaders(Box::new(error))
    }
}

impl From<ManagedBuildError> for BuildError {
    fn from(error: ManagedBuildError) -> Self {
        Self::ManagedBuild(Box::new(error))
    }
}

impl From<HostBuildError> for BuildError {
    fn from(error: HostBuildError) -> Self {
        Self::Host(Box::new(error))
    }
}

impl From<WebBuildError> for BuildError {
    fn from(error: WebBuildError) -> Self {
        Self::Web(Box::new(error))
    }
}

impl From<MobileBundleError> for BuildError {
    fn from(error: MobileBundleError) -> Self {
        Self::Mobile(Box::new(error))
    }
}

impl From<acacia_project::manifest::ManifestError> for BuildError {
    fn from(error: acacia_project::manifest::ManifestError) -> Self {
        Self::Manifest(Box::new(error))
    }
}

impl From<acacia_asset::AssetRegistryError> for BuildError {
    fn from(error: acacia_asset::AssetRegistryError) -> Self {
        Self::AssetRegistry(Box::new(error))
    }
}

impl From<acacia_engine_identity::toolchain::ToolchainError> for BuildError {
    fn from(error: acacia_engine_identity::toolchain::ToolchainError) -> Self {
        Self::EngineToolchain(Box::new(error))
    }
}

impl From<acacia_project::cargo_workspace::ProjectWorkspaceError> for BuildError {
    fn from(error: acacia_project::cargo_workspace::ProjectWorkspaceError) -> Self {
        Self::CargoWorkspace(Box::new(error))
    }
}

impl From<acacia_bindgen::audio_bus_gen::AudioBusGenError> for BuildError {
    fn from(error: acacia_bindgen::audio_bus_gen::AudioBusGenError) -> Self {
        Self::AudioBusConfig(Box::new(error))
    }
}
