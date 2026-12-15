use acacia_gpu::compute_shader::{ComputeShaderEntry, ComputeShaderRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if !value.is_finite() {
            set_last_error("float parameter value must be finite");
            return StatusCode::InvalidArgument;
        }

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_float(h, name, value) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or parameter not found");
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_int(h, name, value) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or parameter not found");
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if !x.is_finite() || !y.is_finite() || !z.is_finite() || !w.is_finite() {
            set_last_error("vector parameter value must be finite");
            return StatusCode::InvalidArgument;
        }

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_vector(h, name, [x, y, z, w]) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or parameter not found");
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeShaderRegistry>();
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_texture_binding(h, name, texture_handle) {
                StatusCode::Ok
            } else {
                set_last_error("invalid shader handle or unsupported texture binding");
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
