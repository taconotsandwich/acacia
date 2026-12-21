use super::*;

/// Check the binding the caller's generated accessor was written against.
///
/// Only a loaded asset can answer: before that there is nothing to compare the
/// signature with, and the write buffers like any other set made before the
/// asset lands. A mismatch means the mesh's targets changed after the binding
/// was generated, so the names compiled into the caller no longer describe this
/// mesh and every one of them is about to silently miss.
fn require_matching_binding(
    world: &mut World,
    entity: acacia_core::Entity,
    binding_signature: u64,
) -> Result<(), StatusCode> {
    let Some(morphs) = resolve_morph_payload(world, entity) else {
        return Ok(());
    };
    if engine::morph_target_data_binding_signature(&morphs) == binding_signature {
        return Ok(());
    }
    set_last_error("morph binding signature mismatch; reimport the model to regenerate its bindings");
    Err(StatusCode::InvalidArgument)
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_morph_binding_weight(
    entity: FfiEntity,
    binding_signature: u64,
    name_ptr: *const u8,
    name_len: i32,
    weight: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_matching_binding(world, e, binding_signature) {
                return status;
            }
            set_blend_shape_weight_on_world(world, e, name, weight)
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_morph_binding_weight(
    entity: FfiEntity,
    binding_signature: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_weight: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_weight.is_null() {
            return report("out_weight", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = require_blend_shape_entity(world, e) {
                return status;
            }
            if let Err(status) = require_matching_binding(world, e, binding_signature) {
                return status;
            }
            match blend_shape_weight_on_world(world, e, name) {
                Ok(weight) => {
                    out_weight.write(weight);
                    StatusCode::Ok
                }
                Err(status) => status,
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
