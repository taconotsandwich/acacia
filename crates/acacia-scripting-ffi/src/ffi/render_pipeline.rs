// The test suite exercises the 3D builtin factory and additive merge against a
// full deferred baseline (and even the 2D-shape cases author `acacia::composite`
// and build `acacia_material` features), so it only compiles with render3d on.
#[cfg(all(test, feature = "acacia-render3d"))]
use acacia_ecs::World;

// Every setting helper configures a 3D-only concrete feature (shadows, indirect
// draw, the material/post stack); a render2d-only build constructs its features
// without any of them, so the whole module is gated to 3D.
#[cfg(feature = "acacia-render3d")]
#[path = "render_pipeline/settings.rs"]
mod settings;

#[path = "render_pipeline/builtin.rs"]
mod builtin;
#[cfg(all(test, feature = "acacia-render3d"))]
use builtin::builtin_feature;

#[path = "render_pipeline/builder.rs"]
mod builder;

mod apply;
mod features;
mod merge;
mod replacement;
pub use apply::acacia_render_pipeline_apply_config;
pub use features::{
    acacia_render_pipeline_get_feature_count, acacia_render_pipeline_get_feature_enabled,
    acacia_render_pipeline_get_feature_id, acacia_render_pipeline_get_feature_name,
    acacia_render_pipeline_set_feature_enabled,
};
pub use merge::apply_project_pipeline;

#[cfg(all(test, feature = "acacia-render3d"))]
mod tests;
