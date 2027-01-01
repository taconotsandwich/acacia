use acacia_core::engine::ToScript;
use acacia_ffi_abi::utf8;
use acacia_render::engine::{
    buffer_handle_from_raw, texture_handle_from_raw, validate_buffer_handle, validate_color_texture_handle,
    validate_texture_handle,
};
use acacia_render::{ComputeDispatchDesc, RenderGraphError};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use glam::Vec4;

use super::{
    PendingPass, StagedComputeStep, clear_last_graph_error, no_active_graph, parse_bool_u8, parse_optional_mat4,
    record_graph_error, validate_param_name, with_active_graph_mut, with_compute_pass,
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
                        StagedComputeStep::SetGlobalFloat(n, v) => pass.set_global_float(&n, v)?,
                        StagedComputeStep::SetGlobalVector(n, v) => pass.set_global_vector(&n, v.to_script())?,
                        StagedComputeStep::SetGlobalMatrix(n, m) => pass.set_global_matrix(&n, m.to_script())?,
                        StagedComputeStep::SetGlobalTexture(n, h) => pass.set_global_texture(&n, h)?,
                        StagedComputeStep::SetKeyword(n, e) => pass.set_keyword(&n, e)?,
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

/// Bind a float global on the active compute pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_global_float(
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        if !value.is_finite() {
            return record_graph_error(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::SetGlobalFloat(name.to_owned(), value));
            Ok(())
        })
    })
}

/// Bind a vector global on the active compute pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_global_vector(
    name_ptr: *const u8,
    name_len: i32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let value = Vec4::new(x, y, z, w);
        if !value.is_finite() {
            return record_graph_error(RenderGraphError::InvalidParameterValue { name: name.to_owned() });
        }
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::SetGlobalVector(name.to_owned(), value));
            Ok(())
        })
    })
}

/// Bind a matrix global on the active compute pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes; `matrix_ptr` points to 16 readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_global_matrix(
    name_ptr: *const u8,
    name_len: i32,
    matrix_ptr: *const f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        if matrix_ptr.is_null() {
            set_last_error("matrix_ptr is null");
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees `matrix_ptr` points to 16 readable floats.
        let mat = match unsafe { parse_optional_mat4(matrix_ptr, name) } {
            Ok(Some(mat)) => mat,
            Ok(None) => return StatusCode::InvalidArgument,
            Err(status) => return status,
        };
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::SetGlobalMatrix(name.to_owned(), mat));
            Ok(())
        })
    })
}

/// Bind a sampled texture global on the active compute pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_global_texture(
    name_ptr: *const u8,
    name_len: i32,
    texture_handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let h = texture_handle_from_raw(texture_handle);
        with_compute_pass(|graph, steps| {
            validate_texture_handle(graph, h).map_err(record_graph_error)?;
            steps.push(StagedComputeStep::SetGlobalTexture(name.to_owned(), h));
            Ok(())
        })
    })
}

/// Set a shader keyword on the active compute pass.
///
/// # Safety
/// `name_ptr` points to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_set_keyword(
    name_ptr: *const u8,
    name_len: i32,
    enabled: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        // SAFETY: caller guarantees readable UTF-8 span.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if let Err(status) = validate_param_name(name) {
            return status;
        }
        let enabled = match parse_bool_u8(enabled, "enabled") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::SetKeyword(name.to_owned(), enabled));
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

/// Record a compute dispatch on the active compute pass.
///
/// # Safety
/// `kernel_ptr` points to `kernel_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_pass_dispatch(
    shader_handle: u64,
    kernel_ptr: *const u8,
    kernel_len: i32,
    groups_x: u32,
    groups_y: u32,
    groups_z: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_graph_error();
        if shader_handle == 0 {
            return record_graph_error(RenderGraphError::InvalidHandle);
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let kernel = match unsafe { utf8(kernel_ptr, kernel_len) } {
            Ok(name) => name,
            Err(err) => return report("kernel_ptr", err),
        };
        if kernel.trim().is_empty() {
            return record_graph_error(RenderGraphError::InvalidKernelName {
                name: kernel.to_owned(),
            });
        }
        if groups_x == 0 || groups_y == 0 || groups_z == 0 {
            return record_graph_error(RenderGraphError::InvalidWorkgroups {
                x: groups_x,
                y: groups_y,
                z: groups_z,
            });
        }
        let desc = ComputeDispatchDesc::new(shader_handle, kernel, groups_x, groups_y, groups_z);
        with_compute_pass(|_, steps| {
            steps.push(StagedComputeStep::Dispatch(desc));
            Ok(())
        })
    })
}
