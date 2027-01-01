use acacia_core::engine::ToScript;
use acacia_ffi_abi::utf8;
use acacia_gpu::ComputeInput;
use acacia_gpu::engine::{compute_input_from_parts, compute_kernel_from_parts};
use acacia_render::RenderGraphError;
use acacia_render::engine::{
    buffer_handle_from_raw, compute_dispatch_from_bits, texture_handle_from_raw, validate_buffer_handle,
    validate_color_texture_handle, validate_texture_handle,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use glam::Vec4;

use super::{
    PendingPass, StagedComputeStep, clear_last_graph_error, no_active_graph, parse_bool_u8, parse_optional_mat4,
    record_graph_error, with_active_graph_mut, with_compute_pass,
};

/// Begin a scoped compute pass on the active render graph.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_begin(name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if name.trim().is_empty() {
            return record_graph_error(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        with_active_graph_mut(|entry| {
            if entry.active_pass.is_some() {
                set_last_error("a render pass builder is already active on this render graph");
                return StatusCode::NotReady;
            }
            entry.active_pass = Some(PendingPass::Compute {
                name: name.to_owned(),
                steps: Vec::new(),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Commit the active compute pass into the scoped render graph.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_end() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        with_active_graph_mut(|entry| {
            let Some(PendingPass::Compute { name, steps }) = entry.active_pass.take() else {
                set_last_error("no active compute pass builder to commit");
                return StatusCode::NotReady;
            };
            match entry.graph_mut().add_compute_pass(&name, |pass| {
                for step in steps {
                    match step {
                        StagedComputeStep::ReadTexture(h) => pass.read_texture(h)?,
                        StagedComputeStep::WriteTexture(h) => pass.write_texture(h)?,
                        StagedComputeStep::ReadBuffer(h) => pass.read_buffer(h)?,
                        StagedComputeStep::WriteBuffer(h) => pass.write_buffer(h)?,
                        StagedComputeStep::SetGlobalFloat(i, v) => pass.set_global_float(i, v)?,
                        StagedComputeStep::SetGlobalVector(i, v) => pass.set_global_vector(i, v.to_script())?,
                        StagedComputeStep::SetGlobalMatrix(i, m) => pass.set_global_matrix(i, m.to_script())?,
                        StagedComputeStep::SetGlobalTexture(i, h) => pass.set_global_texture(i, h)?,
                        StagedComputeStep::AllowPassCulling(a) => pass.allow_pass_culling(a),
                        StagedComputeStep::Dispatch(desc) => pass.dispatch(desc)?,
                    }
                }
                Ok(())
            }) {
                Ok(()) => StatusCode::Ok,
                Err(error) => record_graph_error(error),
            }
        })
        .unwrap_or_else(no_active_graph)
    })
}

/// Abort and discard the active compute pass builder without modifying the graph.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_abort() {
    acacia_ffi_abi::guard(|| {
        let _ = with_active_graph_mut(|entry| {
            if matches!(entry.active_pass, Some(PendingPass::Compute { .. })) {
                entry.active_pass = None;
            }
        });
    });
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_read_texture(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_compute_pass(|graph, steps| {
            validate_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::ReadTexture(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_write_texture(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = texture_handle_from_raw(handle);
        with_compute_pass(|graph, steps| {
            validate_color_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::WriteTexture(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_read_buffer(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = buffer_handle_from_raw(handle);
        with_compute_pass(|graph, steps| {
            validate_buffer_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::ReadBuffer(h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_write_buffer(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let h = buffer_handle_from_raw(handle);
        with_compute_pass(|graph, steps| {
            validate_buffer_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::WriteBuffer(h));
            Ok(())
        })
    })
}

/// Record a value of the input in `input_slot` of the shader `input_shader` on
/// the active compute pass, once it is known to be finite.
fn stage_input(
    input_shader: u64,
    input_slot: u32,
    is_finite: bool,
    step: impl FnOnce(ComputeInput) -> StagedComputeStep,
) -> StatusCode {
    clear_last_graph_error();
    if !is_finite {
        return record_graph_error(RenderGraphError::InvalidParameterValue {
            name: "compute input".to_owned(),
        });
    }
    with_compute_pass(|_, steps| {
        steps.push(step(compute_input_from_parts(input_shader, input_slot)));
        Ok(())
    })
}

/// Set a scalar float input on the active compute pass.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_set_global_float(input_shader: u64, input_slot: u32, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        stage_input(input_shader, input_slot, value.is_finite(), |input| {
            StagedComputeStep::SetGlobalFloat(input, value)
        })
    })
}

/// Set a vec4 input on the active compute pass.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_set_global_vector(
    input_shader: u64,
    input_slot: u32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = Vec4::new(x, y, z, w);
        stage_input(input_shader, input_slot, value.is_finite(), |input| {
            StagedComputeStep::SetGlobalVector(input, value)
        })
    })
}

/// Set a mat4 input on the active compute pass.
///
/// # Safety
/// `matrix_ptr` points to 16 readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_global_matrix(
    input_shader: u64,
    input_slot: u32,
    matrix_ptr: *const f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if matrix_ptr.is_null() {
            set_last_error("matrix_ptr is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees `matrix_ptr` points to 16 readable floats.
        let mat = match unsafe { parse_optional_mat4(matrix_ptr, "compute input") } {
            Ok(Some(mat)) => mat,
            Ok(None) => return StatusCode::InvalidArgument,
            Err(status) => return status,
        };
        stage_input(input_shader, input_slot, true, |input| {
            StagedComputeStep::SetGlobalMatrix(input, mat)
        })
    })
}

/// Bind a graph texture to a sampled texture input on the active compute pass.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_set_global_texture(
    input_shader: u64,
    input_slot: u32,
    texture_handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let input = compute_input_from_parts(input_shader, input_slot);
        let h = texture_handle_from_raw(texture_handle);
        with_compute_pass(|graph, steps| {
            validate_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::SetGlobalTexture(input, h));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_allow_pass_culling(allow: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let allow = match parse_bool_u8(allow, "allow") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::AllowPassCulling(allow));
            Ok(())
        })
    })
}

/// Record on the active compute pass a dispatch of the kernel in
/// `kernel_slot` of the shader `kernel_shader`, by the shader `shader_handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_pass_dispatch(
    shader_handle: u64,
    kernel_shader: u64,
    kernel_slot: u32,
    groups_x: u32,
    groups_y: u32,
    groups_z: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        let kernel = compute_kernel_from_parts(kernel_shader, kernel_slot);
        let desc = match compute_dispatch_from_bits(shader_handle, kernel, [groups_x, groups_y, groups_z]) {
            Ok(desc) => desc,
            Err(error) => return record_graph_error(error),
        };
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::Dispatch(desc));
            Ok(())
        })
    })
}
