use crate::platform::PlatformError;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Platform(#[from] PlatformError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(#[from] acacia_import::ImportFailure),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    ContentImage(#[from] acacia_loader::ContentImageError),

    #[error(transparent)]
    NativeAot(#[from] acacia_scripting_build::NativeAotError),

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

    #[error("no no-std host shape exists yet; bare hosts land with the bare staticlib host")]
    NoStdHostShapeUnavailable,

    #[error("content image runtime manifest not found at {}", path.display())]
    ContentImageRuntimeMissing { path: std::path::PathBuf },

    #[error("generated no_std host graph contains forbidden std widening: {finding}")]
    GeneratedNoStdHostGraphStdWidening { finding: String },

    #[error("[build.host.{profile}].heap_bytes must be greater than zero")]
    ZeroHostHeap { profile: String },

    #[error("{0}")]
    Other(String),
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
