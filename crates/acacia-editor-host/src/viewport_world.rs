#[path = "viewport_world/app.rs"]
pub mod app;
#[path = "viewport_world/authored_renderer.rs"]
mod authored_renderer;
#[path = "viewport_world/canonicalize.rs"]
mod canonicalize;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
#[path = "viewport_world/navigation.rs"]
mod navigation;
#[path = "viewport_world/pipeline.rs"]
mod pipeline;

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "viewport_world/composition.rs"]
mod composition;
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "viewport_world/render2d.rs"]
mod render2d;
#[path = "viewport_world/render3d.rs"]
mod render3d;
#[cfg(feature = "editor-package-acacia-tilemap")]
#[path = "viewport_world/tilemap.rs"]
mod tilemap;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "viewport_world/tilemap3d.rs"]
mod tilemap3d;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "viewport_world/ui.rs"]
mod ui;
#[cfg(feature = "editor-package-acacia-video")]
#[path = "viewport_world/video.rs"]
mod video;

pub use acacia_world_hydrate::{
    clear_direct_hydrated_material_assets, hydrate_material_assets, hydrate_mesh_assets,
    rehydrate_mesh_assets, remove_mesh_assets,
};
#[cfg(feature = "editor-package-acacia-animation3d")]
pub use acacia_world_hydrate::{hydrate_animation_assets, refresh_animation_assets};
#[cfg(test)]
pub use app::TEST_CAPTURE_TIMEOUT;
#[cfg(test)]
pub use app::build_editor_viewport_app;
pub use app::build_editor_viewport_app_with_gpu;
#[cfg(any(test, feature = "test-support"))]
pub use app::shared_test_gpu;
#[cfg_attr(test, allow(unused_imports))]
pub use authored_renderer::compile_project_renderer;
#[cfg(all(
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
pub(crate) use canonicalize::load_project_node_file;
pub use canonicalize::{canonicalize_node_file, canonicalize_project_node_file};
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(crate) use composition::{prepare_scene_renderer, select_project_composition};
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub use pipeline::place_camera2d_layer;
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub use render2d::camera2d_layer_tone_mapped;
