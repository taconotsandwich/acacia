use crate::render_coordinator::NO_WORLD_VIEW;

#[derive(Debug, thiserror::Error)]
pub enum WorldViewError {
    #[error("{NO_WORLD_VIEW}")]
    Unavailable,

    #[error("runtime UI snapshots require the acacia-rendering editor package")]
    UISnapshotsRequireRendering,

    #[error("viewport capture requires the rendering3d editor package")]
    CaptureRequiresRendering3d,

    #[error("project import store load failed: {0}")]
    ImportStoreLoad(#[from] std::io::Error),

    #[error("node instance expansion failed: {0}")]
    NodeInstanceExpansion(#[from] acacia_node::NodeError),

    #[error("Game View renderer has no UIDocumentStore")]
    MissingUIDocumentStore,

    #[error("{}", issues.join("; "))]
    UISnapshotRestore { issues: Vec<String> },

    #[error("{0}")]
    AcaciaRendererConfig(#[source] Box<acacia_render::config::RenderConfigError>),

    #[error("project import store has no editor manifest yet")]
    MissingEditorImportManifest,

    #[error("{0}")]
    Renderer(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl WorldViewError {
    pub fn renderer(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Renderer(Box::new(error))
    }
}
