use acacia_binary::Table;
use acacia_ecs::World;
use acacia_render::config::{merge_pipeline_config_into, RendererContext};
use acacia_render::{PipelineConfig, RenderFeature, RenderPipeline};

use super::builtin::builtin_feature_with_context;

/// Construct the concrete builtin feature for an authored feature id. This is the
/// dependency-inverted feature builder the render crate's merge authority calls:
/// the concrete features live downstream of `acacia-render`, so the composition
/// algorithm there receives their constructor as a closure.
fn build_builtin_feature(
    id: &str,
    settings: &Table,
    context: RendererContext,
) -> Result<Box<dyn RenderFeature>, String> {
    builtin_feature_with_context(id, settings, context)
}

/// Merge an authored (compiled) renderer config additively into the world's live
/// render pipeline via the render crate's single composition authority.
///
/// This preserves the plugin-assembled baseline and layers the authored
/// renderer asset's features on top (matching passes replace in place, new ones
/// add). Called at boot by the runtime consumer that applies the build-baked
/// renderer payload; all composition logic lives in `acacia-render`.
pub fn apply_project_pipeline(world: &mut World, config: &PipelineConfig) -> Result<(), String> {
    let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
        return Err("no RenderPipeline resource present to merge into".to_string());
    };
    merge_pipeline_config_into(config, pipeline, build_builtin_feature)
}
