use crate::platform::PlatformError;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error(transparent)]
    Toolchain(#[from] acacia_project::toolchain::ToolchainError),

    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),

    #[error(transparent)]
    DotnetSdk(acacia_scripting_build::DotnetSdkError),
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Platform(#[from] PlatformError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(acacia_import::ImportFailure),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::AssetRegistryError),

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
    Io(#[from] std::io::Error),

    #[error("bare hosts land with the bare staticlib host")]
    BareHostPending,

    #[error(
        "target 'bare' requires a [build.host.<name>] profile with target = \"<bare triple>\" (for example \"aarch64-unknown-none\"), selected with --host or [build.host] default"
    )]
    BareProfileRequired,

    #[error(
        "[build.host.{profile}].target \"{triple}\" is not a bare-metal triple (expected an OS component of \"none\", like \"aarch64-unknown-none\")"
    )]
    NonBareMetalTriple { profile: String, triple: String },

    #[error("bare requires a no-std host profile")]
    BareRequiresNoStdProfile,

    #[error(
        "host profile '{profile}' is no-std and supports the macos, linux and bare targets; '{target}' needs a std host"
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
    Other(String),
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
            PlayImageBuildError::Capture(error) => Self::Other(error.to_string()),
            PlayImageBuildError::Toolchain(error) => Self::Other(error.to_string()),
            PlayImageBuildError::EngineSource(error) => Self::EngineSource(error),
            PlayImageBuildError::Other(message) => Self::Other(message),
        }
    }
}

impl From<acacia_project::native_plugins::NativePluginError> for BuildError {
    fn from(error: acacia_project::native_plugins::NativePluginError) -> Self {
        match error {
            acacia_project::native_plugins::NativePluginError::Process(error) => Self::Process(error),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<acacia_project::native_build::NativeBuildError> for BuildError {
    fn from(error: acacia_project::native_build::NativeBuildError) -> Self {
        match error {
            acacia_project::native_build::NativeBuildError::Process(error) => Self::Process(error),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<acacia_import::ImportFailure> for BuildError {
    fn from(error: acacia_import::ImportFailure) -> Self {
        match error.into_process() {
            Ok(error) => Self::Process(error),
            Err(error) => Self::Import(error),
        }
    }
}

#[cfg(feature = "acacia-rendering")]
impl From<acacia_shader_aot::ShaderLibraryBuildError> for BuildError {
    fn from(error: acacia_shader_aot::ShaderLibraryBuildError) -> Self {
        match error {
            acacia_shader_aot::ShaderLibraryBuildError::Process(error) => Self::Process(error),
            error => Self::Other(error.to_string()),
        }
    }
}
