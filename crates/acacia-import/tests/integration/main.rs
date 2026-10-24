//! The crate's one integration test binary.

#[cfg(all(feature = "acacia-ui", feature = "import-worker-fixtures"))]
mod editor_folder_documents;
#[cfg(all(
    feature = "acacia-graph",
    feature = "acacia-rendering",
    feature = "import-worker-fixtures"
))]
mod graph_pipeline;
#[cfg(feature = "import-worker-fixtures")]
mod integration;
#[cfg(all(
    feature = "import-worker-fixtures",
    any(
        feature = "acacia-import-obj",
        all(feature = "acacia-import-gltf", feature = "acacia-animation3d")
    )
))]
mod model_dirty_tracking;
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-animation3d",
    feature = "import-worker-fixtures"
))]
mod model_parity;
#[cfg(feature = "import-worker-fixtures")]
mod native_importer_workflow;
#[cfg(feature = "import-worker-fixtures")]
mod strict_contract;
#[cfg(feature = "import-worker-fixtures")]
mod support;
#[cfg(all(feature = "acacia-rendering2d", feature = "import-worker-fixtures"))]
mod tiled_full_pipeline;
#[cfg(feature = "import-worker-fixtures")]
mod worker_process;

#[cfg(all(feature = "acacia-rendering3d", feature = "import-worker-fixtures"))]
mod baked_lighting;
