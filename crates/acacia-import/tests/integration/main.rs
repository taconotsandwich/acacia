//! The crate's one integration test binary.

#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering3d"))]
mod import_baked_lighting;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-graph",
    feature = "acacia-rendering",
    feature = "shader-compiler",
    feature = "test-graph"
))]
mod import_graph_pipeline;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering"))]
mod import_image_algorithm;
#[cfg(all(
    feature = "import-worker-fixtures",
    any(
        feature = "acacia-import-obj",
        all(feature = "acacia-import-gltf", feature = "acacia-animation3d")
    )
))]
mod import_model_dirty_tracking;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-animation3d",
    feature = "test-animation3d"
))]
mod import_model_parity;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "test-animation3d"
))]
mod import_sprite;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering2d"))]
mod import_sprite_sheet;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-terrain3d",
    feature = "test-terrain3d"
))]
mod import_terrain;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-ui"))]
mod import_ui_copy_assets;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-ui", feature = "test-ui"))]
mod import_ui_documents;
#[cfg(all(unix, feature = "import-worker-fixtures", feature = "acacia-video"))]
mod import_video_supervisor;
#[cfg(feature = "import-worker-fixtures")]
mod integration;
#[cfg(feature = "import-worker-fixtures")]
mod native_importer_workflow;
#[cfg(feature = "import-worker-fixtures")]
mod strict_contract;
#[cfg(feature = "import-worker-fixtures")]
mod support;
#[cfg(feature = "import-worker-fixtures")]
mod worker_process;
