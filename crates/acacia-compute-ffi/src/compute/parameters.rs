use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ffi_abi::utf8;
use acacia_gpu::compute_shader::{ComputeParameterError, ComputeShaderEntry, ComputeShaderRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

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

/// Bind a texture to a shader by name (recorded for later GPU dispatch).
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
    texture_handle: u64,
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
            let texture = texture_ref_from_parts(TextureRefParts::Runtime(texture_handle));
            match reg.set_texture_binding(h, name, texture) {
                Ok(()) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(&error.to_string());
                    StatusCode::InvalidArgument
                }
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
