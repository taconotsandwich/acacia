#[path = "viewport_world/app.rs"]
pub mod app;
#[path = "viewport_world/authored_renderer.rs"]
pub mod authored_renderer;
#[path = "viewport_world/pipeline.rs"]
pub mod pipeline;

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
