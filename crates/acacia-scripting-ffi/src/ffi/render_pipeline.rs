// The full-replace tests build worlds through the FFI helpers and populate a
// constructor registry from the render packages, so they only compile with
// render3d on (the 2D/UI arms are additionally feature-gated within the tests).
#[cfg(all(test, feature = "acacia-rendering3d"))]
use acacia_ecs::World;

#[path = "render_pipeline/builder.rs"]
mod builder;

mod apply;
mod features;
mod replacement;
pub use apply::acacia_render_pipeline_apply_config;
pub use features::{
    acacia_render_pipeline_get_feature_count, acacia_render_pipeline_get_feature_enabled,
    acacia_render_pipeline_get_feature_id, acacia_render_pipeline_get_feature_name,
    acacia_render_pipeline_set_feature_enabled,
};

#[cfg(all(test, feature = "acacia-rendering3d"))]
#[path = "../tests/ffi/render_pipeline/mod.rs"]
mod tests;
