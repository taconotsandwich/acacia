#[derive(Debug, thiserror::Error)]
pub(crate) enum RuntimeError {
    #[error("{0}")]
    IO(#[from] std::io::Error),
    #[error("{0}")]
    Asset(#[from] acacia_loader::AssetError),
    #[error("{0}")]
    Node(#[from] acacia_node::NodeError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Startup(String),
    #[cfg(any(target_arch = "wasm32", test))]
    #[error("{0}")]
    Web(String),
    #[cfg(all(target_arch = "wasm32", feature = "project-tests"))]
    #[error("{0}")]
    Prepare(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[cfg(any(target_arch = "wasm32", test))]
    #[error("web application boot failed: {boot}; application shutdown also failed: {shutdown}")]
    WebBootAndShutdown {
        #[source]
        boot: Box<RuntimeError>,
        shutdown: acacia_app::ShutdownError,
    },
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[cfg(all(target_arch = "wasm32", feature = "acacia-rendering"))]
    #[error("{0}")]
    Gpu(#[from] acacia_gpu::GpuError),
    #[cfg(all(target_arch = "wasm32", feature = "internal-window"))]
    #[error("{0}")]
    Winit(#[from] acacia_winit::WinitError),
}
