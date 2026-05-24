use crate::bundle::WebBundleError;
use crate::manifest::ManifestError;
use crate::platform::PlatformError;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),

    #[error(transparent)]
    Platform(#[from] PlatformError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    NativeAot(#[from] acacia_scripting_build::NativeAotError),

    #[error(transparent)]
    WasmAot(#[from] acacia_scripting_build::WasmAotError),

    #[error(transparent)]
    WasmBundle(#[from] acacia_scripting_build::WasmBundleError),

    #[error(transparent)]
    WebBundle(#[from] WebBundleError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}
