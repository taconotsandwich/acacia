#[cfg(test)]
use acacia_ecs::World;

#[path = "render_pipeline/settings.rs"]
mod settings;

#[path = "render_pipeline/builtin.rs"]
mod builtin;
#[cfg(test)]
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
pub use merge::acacia_render_pipeline_apply_config_additive;
#[cfg(test)]
use merge::{canonical_feature_rank, canonical_insert_index};

#[cfg(test)]
mod tests;
