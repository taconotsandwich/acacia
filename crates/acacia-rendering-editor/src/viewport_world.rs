#[path = "viewport_world/app.rs"]
pub mod app;
#[path = "viewport_world/authored_renderer.rs"]
pub mod authored_renderer;
#[path = "viewport_world/pipeline.rs"]
pub mod pipeline;

#[cfg(test)]
pub use app::build_editor_viewport_app;
pub use app::build_editor_viewport_app_with_gpu;
#[cfg(any(test, feature = "test-support"))]
pub use app::shared_test_gpu;
pub use authored_renderer::compile_project_renderer;
