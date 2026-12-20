use acacia_core::Entity;
use acacia_ffi_abi::{slice, utf8};
use acacia_render::RenderPassEvent;
use acacia_render::script_feature::{
    MAX_PASS_BUFFER_BYTES, ScriptFeatureSubmissionError, submit_script_feature_passes,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use super::features::{config_error_status, parse_kind, parse_renderer_id};

fn submission_error_status(err: ScriptFeatureSubmissionError) -> StatusCode {
    match err {
        ScriptFeatureSubmissionError::Config(config_err) => config_error_status(config_err),
        other => {
            set_last_error(&other.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// Validate and submit a versioned per-camera declared pass buffer for a
/// script render feature on the addressed renderer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `feature_id_ptr`, `event_ptr` and `passes_ptr` reference their stated readable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_submit_script_feature_passes(
    kind: u32,
    renderer_id_ptr: *const u8,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    event_ptr: *const u8,
    event_len: i32,
    order: i32,
    camera_entity: u64,
    passes_ptr: *const u8,
    passes_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if feature_id.trim().is_empty() {
            set_last_error("script render feature ID must not be empty");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let event_str = match unsafe { utf8(event_ptr, event_len) } {
            Ok(event) => event,
            Err(err) => return report("event_ptr", err),
        };
        let Some(event) = RenderPassEvent::from_name(event_str) else {
            set_last_error(&format!("unknown render pass event \"{event_str}\""));
            return StatusCode::InvalidArgument;
        };
        if passes_len < 0 || passes_len as usize > MAX_PASS_BUFFER_BYTES {
            set_last_error(&format!(
                "pass buffer length {passes_len} is out of bounds (max {MAX_PASS_BUFFER_BYTES})"
            ));
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable byte span of `passes_len` bytes.
        let passes_bytes = match unsafe { slice(passes_ptr, passes_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("passes_ptr", err),
        };
        let camera = if camera_entity == 0 {
            None
        } else {
            Some(Entity::new(camera_entity as u32, (camera_entity >> 32) as u32))
        };

        with_world_mut(|world| {
            match submit_script_feature_passes(world, kind, renderer, feature_id, event, order, camera, passes_bytes) {
                Ok(()) => StatusCode::Ok,
                Err(err) => submission_error_status(err),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/script_feature.rs"]
mod tests;
