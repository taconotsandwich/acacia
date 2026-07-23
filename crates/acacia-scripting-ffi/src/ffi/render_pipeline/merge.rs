use acacia_binary::Table;
use acacia_ecs::World;
use acacia_render::config::{merge_pipeline_config_into, RendererContext};
use acacia_render::{PipelineConfig, RenderFeature, RenderPipeline};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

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
/// Used both by the FFI veneer below (editor/authoring) and, from the runtime,
/// by the startup consumer that applies the build-baked renderer payload.
pub fn apply_project_pipeline(world: &mut World, config: &PipelineConfig) -> Result<(), String> {
    let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
        return Err("no RenderPipeline resource present to merge into".to_string());
    };
    merge_pipeline_config_into(config, pipeline, build_builtin_feature)
}

/// Merge an authored renderer config additively into the live render pipeline.
///
/// Unlike `acacia_render_pipeline_apply_config`, which replaces the pipeline
/// wholesale from scratch, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top. Thin veneer over
/// [`apply_project_pipeline`]; all composition logic lives in `acacia-render`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of binary-value data.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config_additive(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_bytes = unsafe { std::slice::from_raw_parts(config_ptr, config_len as usize) };
    let config = match PipelineConfig::from_binary(config_bytes) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid binary render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| match apply_project_pipeline(world, &config) {
        Ok(()) => StatusCode::Ok,
        Err(err) => {
            set_last_error(&err);
            StatusCode::InvalidArgument
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
