#[path = "viewport_world/app.rs"]
pub mod app;
#[path = "viewport_world/authored_renderer.rs"]
pub mod authored_renderer;
#[path = "viewport_world/pipeline.rs"]
pub mod pipeline;

#[cfg(feature = "rendering2d")]
#[path = "viewport_world/composition.rs"]
mod composition;
#[cfg(feature = "rendering2d")]
#[path = "viewport_world/render2d.rs"]
mod render2d;
#[path = "viewport_world/render3d.rs"]
mod render3d;

pub use acacia_world_hydrate::{
    clear_direct_hydrated_material_assets, hydrate_material_assets, hydrate_mesh_assets,
    rehydrate_mesh_assets, remove_mesh_assets,
};
#[cfg(test)]
pub use app::build_editor_viewport_app;
pub use app::build_editor_viewport_app_with_gpu;
#[cfg(any(test, feature = "test-support"))]
pub use app::shared_test_gpu;
pub use authored_renderer::compile_project_renderer;
#[cfg(feature = "rendering2d")]
pub(crate) use composition::{prepare_scene_renderer, select_project_composition};
#[cfg(feature = "rendering2d")]
pub use pipeline::place_camera2d_layer;
#[cfg(feature = "rendering2d")]
pub use render2d::camera2d_layer_tone_mapped;
