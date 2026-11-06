use acacia_gpu::compute_shader::{ComputeShaderEntry, ComputeShaderRegistry};
use acacia_gpu::handle::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

/// Set a scalar float parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_float(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    if name_ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    if !value.is_finite() {
        set_last_error("float parameter value must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
}

/// Set a scalar int parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_int(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    if name_ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
}

/// Set a vec4 parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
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
    if name_ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    if !x.is_finite() || !y.is_finite() || !z.is_finite() || !w.is_finite() {
        set_last_error("vector parameter value must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
}

/// Bind a compute buffer to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_buffer(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    buffer_handle: u64,
) -> StatusCode {
    if name_ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in binding name");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
}

/// Bind a texture to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_set_texture(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    texture_handle: u64,
) -> StatusCode {
    if name_ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in binding name");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
}
