use acacia_core::TextureRef;
use acacia_ffi_abi::{In, utf8};
use acacia_gpu::compute_shader::{
    ComputeBindingError, ComputeParameterError, ComputeShaderEntry, ComputeShaderRegistry,
};
use acacia_gpu::engine::RuntimeRenderTextureState;
use acacia_gpu::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{StatusCode, report};

/// The status a texture binding write reports, recording the error's message.
fn binding_status(result: Result<(), ComputeBindingError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(&error.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// The status a parameter write reports, recording the error's message.
fn parameter_status(result: Result<(), ComputeParameterError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(&error.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// Set a scalar float parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_float(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let mut reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            parameter_status(reg.set_float(h, name, value))
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set a scalar int parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_int(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let mut reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            parameter_status(reg.set_int(h, name, value))
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set a vec4 parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_vector(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let mut reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            parameter_status(reg.set_vector(h, name, [x, y, z, w]))
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Bind a compute buffer to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_buffer(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    buffer_handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        match with_world_mut(|world| {
            let mut reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_buffer_binding(h, name, buffer_handle) {
                StatusCode::Ok
            } else {
                set_last_error("invalid shader handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Bind a sampled texture reference to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_texture(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    texture: In<'_, FfiTextureRef>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let texture: TextureRef = match texture_ref("texture", texture) {
            Ok(texture) => texture,
            Err(status) => return status,
        };

        match with_world_mut(|world| {
            let Some(mut reg) = world.get_resource_mut::<ComputeShaderRegistry>() else {
                set_last_error("compute shader registry missing");
                return StatusCode::InternalError;
            };
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            binding_status(reg.set_texture_binding(h, name, texture))
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Bind an owned render texture to a write-only storage texture binding by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_storage_texture(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    runtime_render_texture: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        match with_world_mut(|world| {
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            let shader_live = match world.get_resource::<ComputeShaderRegistry>() {
                Some(reg) => reg.get(h).is_some(),
                None => {
                    set_last_error("compute shader registry missing");
                    return StatusCode::InternalError;
                }
            };
            if !shader_live {
                return binding_status(Err(ComputeBindingError::InvalidShaderHandle));
            }
            let rt_handle: Handle<RuntimeRenderTextureEntry> =
                Handle::from_bits(runtime_render_texture).unwrap_or(Handle::PLACEHOLDER);
            let Some((format, sample_count)) = (match world.get_resource::<RuntimeRenderTextureRegistry>() {
                Some(runtime_render_textures) => runtime_render_textures
                    .get(rt_handle)
                    .map(|entry| (entry.format, RuntimeRenderTextureState::of(entry).sample_count)),
                None => {
                    set_last_error("render texture registry missing");
                    return StatusCode::InternalError;
                }
            }) else {
                return binding_status(Err(ComputeBindingError::InvalidRuntimeRenderTextureHandle {
                    name: name.to_string(),
                }));
            };
            let mut reg = world.resource_mut::<ComputeShaderRegistry>();
            binding_status(reg.set_storage_texture_binding(h, name, rt_handle, format, sample_count))
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
