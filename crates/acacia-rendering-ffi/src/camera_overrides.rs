use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, slice, utf8};
use acacia_render::CameraRenderOverrides;
use acacia_render::engine::{
    apply_clear_all, apply_clear_feature_enabled, apply_clear_feature_setting, apply_set_feature_enabled,
    apply_set_feature_setting, check_feature_id, check_setting_key, setting_value_from_binary_value,
    setting_value_kind_from_u8, setting_value_kind_to_u8, setting_value_to_binary_value,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const OVERLAY: &str = "acacia.render.CameraRenderOverrides";

fn read_state(entity: Entity) -> Result<Option<CameraRenderOverrides>, StatusCode> {
    with_world(|world| {
        if !world.is_alive(entity) {
            return Err(StatusCode::EntityDead);
        }
        if is_deferred()
            && let Some(pending) = overlay_get_value::<Option<CameraRenderOverrides>>(entity, OVERLAY)
        {
            return Ok(pending);
        }
        Ok(world
            .get_component::<CameraRenderOverrides>(entity)
            .map(|component| component.clone()))
    })
    .unwrap_or(Err(StatusCode::InternalError))
}

pub(crate) fn camera_render_overrides_exists(world: &acacia_ecs::World, entity: Entity) -> bool {
    if is_deferred()
        && let Some(pending) = overlay_get_value::<Option<CameraRenderOverrides>>(entity, OVERLAY)
    {
        return pending.is_some();
    }
    world.get_component::<CameraRenderOverrides>(entity).is_some()
}

fn read_overrides(entity: Entity) -> Result<CameraRenderOverrides, StatusCode> {
    read_state(entity)?.ok_or_else(|| {
        set_last_error("entity has no CameraRenderOverrides");
        StatusCode::ComponentNotFound
    })
}

fn write_overrides(entity: Entity, overrides: Option<CameraRenderOverrides>) -> StatusCode {
    if is_deferred() {
        overlay_record_value(entity, OVERLAY, overrides.clone());
    }
    let apply = move |world: &mut acacia_ecs::World| {
        if !world.is_alive(entity) {
            return;
        }
        if let Some(overrides) = overrides {
            world.add_component(entity, overrides);
        } else {
            world.remove_component::<CameraRenderOverrides>(entity);
        }
    };
    if is_deferred() {
        push_world_command(apply);
        StatusCode::Ok
    } else {
        with_world_mut(apply)
            .map(|()| StatusCode::Ok)
            .unwrap_or(StatusCode::InternalError)
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera_render_overrides_add(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        match read_state(entity) {
            Ok(Some(_)) => StatusCode::AlreadyExists,
            Ok(None) => write_overrides(entity, Some(CameraRenderOverrides::default())),
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera_render_overrides_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        match read_overrides(entity) {
            Ok(_) => write_overrides(entity, None),
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera_render_overrides_is_empty(entity: FfiEntity, out_empty: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_empty.is_null() {
            return report("out_empty", ArgError::Null { len: None });
        }
        let overrides = match read_overrides(Entity::from(entity)) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        out_empty.write(u8::from(overrides.is_empty()));
        StatusCode::Ok
    })
}

/// # Safety
///
/// `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_get_feature_enabled(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    out_has_value: Out<'_, u8>,
    out_enabled: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_value.is_null() {
            return report("out_has_value", ArgError::Null { len: None });
        }
        if out_enabled.is_null() {
            return report("out_enabled", ArgError::Null { len: None });
        }
        // SAFETY: caller guarantees `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let overrides = match read_overrides(Entity::from(entity)) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        match overrides.feature_enabled(feature_id) {
            Some(enabled) => {
                out_has_value.write(1);
                out_enabled.write(u8::from(enabled));
            }
            None => {
                out_has_value.write(0);
                out_enabled.write(0);
            }
        }
        StatusCode::Ok
    })
}

/// # Safety
///
/// `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_set_feature_enabled(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    enabled: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller guarantees `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let enabled = match enabled {
            0 => false,
            1 => true,
            _ => {
                set_last_error("enabled must be 0 or 1");
                return StatusCode::InvalidArgument;
            }
        };
        let entity = Entity::from(entity);
        let mut overrides = match read_overrides(entity) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        apply_set_feature_enabled(&mut overrides, feature_id.to_owned(), enabled);
        write_overrides(entity, Some(overrides))
    })
}

/// # Safety
///
/// `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_clear_feature_enabled(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_removed.is_null() {
            return report("out_removed", ArgError::Null { len: None });
        }
        // SAFETY: caller guarantees `feature_id_ptr` points to `feature_id_len` readable UTF-8 bytes.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let entity = Entity::from(entity);
        let mut overrides = match read_overrides(entity) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        let removed = apply_clear_feature_enabled(&mut overrides, feature_id);
        out_removed.write(u8::from(removed));
        write_overrides(entity, Some(overrides))
    })
}

/// # Safety
///
/// `feature_id_ptr`, `key_ptr`, and `out_value_ptr` reference their stated spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_get_feature_setting(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_has_value: Out<'_, u8>,
    out_kind: Out<'_, u8>,
    out_value_ptr: *mut u8,
    value_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_value.is_null() {
            return report("out_has_value", ArgError::Null { len: None });
        }
        if out_kind.is_null() {
            return report("out_kind", ArgError::Null { len: None });
        }
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: caller guarantees readable UTF-8 spans.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 spans.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        if let Err(err) = check_setting_key(key) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let capacity = match i32::try_from(value_capacity) {
            Ok(capacity) => capacity,
            Err(_) => {
                set_last_error("value buffer capacity is too large");
                return StatusCode::InvalidArgument;
            }
        };
        // SAFETY: caller guarantees `out_value_ptr` is null or points to `value_capacity` writable bytes.
        let out = match unsafe { query_out_slice(out_value_ptr, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_value_ptr", err),
        };
        let overrides = match read_overrides(Entity::from(entity)) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        let Some(value) = overrides.feature_setting(feature_id, key) else {
            out_has_value.write(0);
            out_kind.write(0);
            out_required.write(0);
            return StatusCode::Ok;
        };
        let binary = match setting_value_to_binary_value(value) {
            Ok(binary) => binary,
            Err(err) => {
                set_last_error(&err.to_string());
                return StatusCode::InternalError;
            }
        };
        let bytes = match acacia_binary::binary_value::encode(&binary) {
            Ok(bytes) => bytes,
            Err(err) => {
                set_last_error(&format!("failed to encode camera override setting value: {err}"));
                return StatusCode::InternalError;
            }
        };
        let Ok(needed) = u32::try_from(bytes.len()) else {
            set_last_error("encoded setting value is too large");
            return StatusCode::InternalError;
        };
        out_has_value.write(1);
        out_kind.write(setting_value_kind_to_u8(value.kind()));
        out_required.write(needed);
        if out.len() < bytes.len() {
            set_last_error("insufficient setting value output capacity");
            return StatusCode::InvalidArgument;
        }
        let _ = copy_exact(out, &bytes);
        StatusCode::Ok
    })
}

/// # Safety
///
/// `feature_id_ptr`, `key_ptr`, and `value_ptr` reference their stated readable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_set_feature_setting(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    key_ptr: *const u8,
    key_len: i32,
    kind: u8,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller guarantees readable UTF-8 span.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        if let Err(err) = check_setting_key(key) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let Some(kind) = setting_value_kind_from_u8(kind) else {
            set_last_error(&format!("invalid setting value kind {kind}"));
            return StatusCode::InvalidArgument;
        };
        // SAFETY: caller guarantees readable byte span.
        let bytes = match unsafe { slice(value_ptr, value_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("value_ptr", err),
        };
        let decoded = match acacia_binary::binary_value::decode(bytes) {
            Ok(value) => value,
            Err(err) => {
                set_last_error(&format!("invalid binary setting value: {err}"));
                return StatusCode::InvalidArgument;
            }
        };
        let setting_value = match setting_value_from_binary_value(kind, &decoded) {
            Ok(value) => value,
            Err(err) => {
                set_last_error(&err.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        let entity = Entity::from(entity);
        let mut overrides = match read_overrides(entity) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        apply_set_feature_setting(&mut overrides, feature_id.to_owned(), key.to_owned(), setting_value);
        write_overrides(entity, Some(overrides))
    })
}

/// # Safety
///
/// `feature_id_ptr` and `key_ptr` reference their stated readable UTF-8 spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera_render_overrides_clear_feature_setting(
    entity: FfiEntity,
    feature_id_ptr: *const u8,
    feature_id_len: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_removed.is_null() {
            return report("out_removed", ArgError::Null { len: None });
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let feature_id = match unsafe { utf8(feature_id_ptr, feature_id_len) } {
            Ok(id) => id,
            Err(err) => return report("feature_id_ptr", err),
        };
        if let Err(err) = check_feature_id(feature_id) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable UTF-8 span.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        if let Err(err) = check_setting_key(key) {
            set_last_error(&err.to_string());
            return StatusCode::InvalidArgument;
        }
        let entity = Entity::from(entity);
        let mut overrides = match read_overrides(entity) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        let removed = apply_clear_feature_setting(&mut overrides, feature_id, key);
        out_removed.write(u8::from(removed));
        write_overrides(entity, Some(overrides))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera_render_overrides_clear_all(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        let mut overrides = match read_overrides(entity) {
            Ok(overrides) => overrides,
            Err(status) => return status,
        };
        apply_clear_all(&mut overrides);
        write_overrides(entity, Some(overrides))
    })
}

#[cfg(test)]
#[path = "tests/camera_overrides.rs"]
mod tests;
