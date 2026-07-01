use super::*;

/// # Safety
///
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_create_pbr(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    metallic: f32,
    roughness: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.contains(mat_id) {
            set_last_error("material already exists");
            return StatusCode::AlreadyExists;
        }
        store.insert(
            mat_id,
            PbrMaterial {
                base_color: [r, g, b, a],
                metallic,
                roughness,
                ..Default::default()
            },
        );
        StatusCode::Ok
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
/// `out_metallic` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_metallic(
    id_lo: u64,
    id_hi: u64,
    out_metallic: *mut f32,
) -> StatusCode {
    if out_metallic.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_metallic = mat.metallic;
        }
        StatusCode::Ok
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
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_metallic(
    id_lo: u64,
    id_hi: u64,
    metallic: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        mat.metallic = metallic;
        StatusCode::Ok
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
/// `out_roughness` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_roughness(
    id_lo: u64,
    id_hi: u64,
    out_roughness: *mut f32,
) -> StatusCode {
    if out_roughness.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_roughness = mat.roughness;
        }
        StatusCode::Ok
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
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_roughness(
    id_lo: u64,
    id_hi: u64,
    roughness: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        mat.roughness = roughness;
        StatusCode::Ok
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
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_base_texture(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    if out_asset_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(texture) = material_base_texture(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        let bytes = texture.map(|id| *id.uuid().as_bytes()).unwrap_or([0u8; 16]);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_asset_id, 16);
        }
        StatusCode::Ok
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
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_base_texture(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let texture = match unsafe { asset_id_from_ptr(asset_id_ptr) } {
        Ok(texture) => texture,
        Err(status) => {
            set_last_error("null asset id pointer");
            return status;
        }
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_base_texture(store, mat_id, texture) {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

unsafe fn acacia_material_get_pbr_texture_slot(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
    slot: PbrTextureSlot,
) -> StatusCode {
    if out_asset_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.get::<PbrMaterial>(mat_id).is_none() {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        }
        let bytes = pbr_texture_slot(store, mat_id, slot)
            .map(|id| *id.uuid().as_bytes())
            .unwrap_or([0u8; 16]);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_asset_id, 16);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

unsafe fn acacia_material_set_pbr_texture_slot(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
    slot: PbrTextureSlot,
) -> StatusCode {
    let texture = match unsafe { asset_id_from_ptr(asset_id_ptr) } {
        Ok(texture) => texture,
        Err(status) => {
            set_last_error("null asset id pointer");
            return status;
        }
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_pbr_texture_slot(store, mat_id, slot, texture) {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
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
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_normal_texture(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_texture_slot(id_lo, id_hi, out_asset_id, PbrTextureSlot::Normal)
    }
}

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_normal_texture(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
) -> StatusCode {
    unsafe {
        acacia_material_set_pbr_texture_slot(id_lo, id_hi, asset_id_ptr, PbrTextureSlot::Normal)
    }
}

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_metallic_roughness_texture(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_texture_slot(
            id_lo,
            id_hi,
            out_asset_id,
            PbrTextureSlot::MetallicRoughness,
        )
    }
}

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_metallic_roughness_texture(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
) -> StatusCode {
    unsafe {
        acacia_material_set_pbr_texture_slot(
            id_lo,
            id_hi,
            asset_id_ptr,
            PbrTextureSlot::MetallicRoughness,
        )
    }
}

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_occlusion_texture(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_texture_slot(id_lo, id_hi, out_asset_id, PbrTextureSlot::Occlusion)
    }
}

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_occlusion_texture(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
) -> StatusCode {
    unsafe {
        acacia_material_set_pbr_texture_slot(id_lo, id_hi, asset_id_ptr, PbrTextureSlot::Occlusion)
    }
}

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_emissive_texture(
    id_lo: u64,
    id_hi: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_texture_slot(id_lo, id_hi, out_asset_id, PbrTextureSlot::Emissive)
    }
}

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_emissive_texture(
    id_lo: u64,
    id_hi: u64,
    asset_id_ptr: *const u8,
) -> StatusCode {
    unsafe {
        acacia_material_set_pbr_texture_slot(id_lo, id_hi, asset_id_ptr, PbrTextureSlot::Emissive)
    }
}

unsafe fn acacia_material_get_pbr_scalar_slot(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut f32,
    slot: PbrScalarSlot,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(value) = pbr_scalar_slot(store, mat_id, slot) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        unsafe { *out_value = value };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn acacia_material_set_pbr_scalar_slot(
    id_lo: u64,
    id_hi: u64,
    value: f32,
    slot: PbrScalarSlot,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_pbr_scalar_slot(store, mat_id, slot, value) {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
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
/// `out_value` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_normal_scale(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut f32,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_scalar_slot(id_lo, id_hi, out_value, PbrScalarSlot::NormalScale)
    }
}

#[no_mangle]
pub extern "C" fn acacia_material_set_normal_scale(
    id_lo: u64,
    id_hi: u64,
    value: f32,
) -> StatusCode {
    acacia_material_set_pbr_scalar_slot(id_lo, id_hi, value, PbrScalarSlot::NormalScale)
}

/// # Safety
///
/// `out_value` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_occlusion_strength(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut f32,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_scalar_slot(
            id_lo,
            id_hi,
            out_value,
            PbrScalarSlot::OcclusionStrength,
        )
    }
}

#[no_mangle]
pub extern "C" fn acacia_material_set_occlusion_strength(
    id_lo: u64,
    id_hi: u64,
    value: f32,
) -> StatusCode {
    acacia_material_set_pbr_scalar_slot(id_lo, id_hi, value, PbrScalarSlot::OcclusionStrength)
}

/// # Safety
///
/// `out_value` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_emissive_strength(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut f32,
) -> StatusCode {
    unsafe {
        acacia_material_get_pbr_scalar_slot(
            id_lo,
            id_hi,
            out_value,
            PbrScalarSlot::EmissiveStrength,
        )
    }
}

#[no_mangle]
pub extern "C" fn acacia_material_set_emissive_strength(
    id_lo: u64,
    id_hi: u64,
    value: f32,
) -> StatusCode {
    acacia_material_set_pbr_scalar_slot(id_lo, id_hi, value, PbrScalarSlot::EmissiveStrength)
}
