#[path = "render_pipeline/builder.rs"]
mod builder;

mod apply;
mod features;
mod quality;
pub use apply::acacia_render_pipeline_apply_config;
pub use features::{
    acacia_render_pipeline_get_feature_count, acacia_render_pipeline_get_feature_enabled,
    acacia_render_pipeline_get_feature_id, acacia_render_pipeline_get_feature_name,
    acacia_render_pipeline_set_feature_enabled,
};
pub use quality::{acacia_render_pipeline_get_quality_level, acacia_render_pipeline_set_quality_level};
