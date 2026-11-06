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
    if morphs.binding_signature() == binding_signature {
        return Ok(());
    }
    set_last_error(
        "morph binding signature mismatch; reimport the model to regenerate its bindings",
    );
    Err(StatusCode::InvalidArgument)
}

/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_morph_binding_weight(
    entity: FfiEntity,
    binding_signature: u64,
    name_ptr: *const u8,
    name_len: i32,
    weight: f32,
) -> StatusCode {
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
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
}

/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out_weight` must
/// point to a valid, writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_morph_binding_weight(
    entity: FfiEntity,
    binding_signature: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_weight: *mut f32,
) -> StatusCode {
    if out_weight.is_null() {
        set_last_error("null blend shape weight output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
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
                unsafe { *out_weight = weight };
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
}
