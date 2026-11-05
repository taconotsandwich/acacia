use super::*;

/// # Safety
///
/// World pointer must be set.
#[unsafe(no_mangle)]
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
    match write_resource_optional::<MaterialStore, _>(|store| {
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
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[unsafe(no_mangle)]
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
    match read_resource_optional::<MaterialStore, _>(|store| {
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
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[unsafe(no_mangle)]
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
    match write_resource_optional::<MaterialStore, _>(|store| {
        if !set_material_base_texture(store, mat_id, texture) {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[path = "pbr/textures.rs"]
mod textures;
pub(super) use textures::{read_slot, slot_word_count, write_slot};
