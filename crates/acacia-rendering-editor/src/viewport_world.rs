#[path = "viewport_world/app.rs"]
pub mod app;
#[path = "viewport_world/pipeline.rs"]
pub mod pipeline;

#[cfg(test)]
pub use app::build_editor_viewport_app;
pub use app::build_editor_viewport_app_with_gpu;
#[cfg(any(test, feature = "test-support"))]
pub use app::shared_test_gpu;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    app::register(registry);
    #[cfg(test)]
    app::register_tests(registry);
}
