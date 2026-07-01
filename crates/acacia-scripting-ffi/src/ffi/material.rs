use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use acacia_material::{
    AlphaMode, LitMaterial, MaterialStore, PbrMaterial, StylizedMaterial, UnlitMaterial,
};

#[path = "material/helpers.rs"]
mod helpers;

use helpers::{
    asset_id_from_ptr, material_base_color, material_base_runtime_texture, material_base_texture,
    material_id_from_halves, material_offset, material_tiling, pbr_scalar_slot, pbr_texture_slot,
    pipeline_kind_to_u8, set_material_alpha_mode, set_material_base_color,
    set_material_base_runtime_texture, set_material_base_texture, set_material_offset,
    set_material_tiling, set_pbr_scalar_slot, set_pbr_texture_slot, set_stylized_color_slot,
    set_stylized_scalar_slot, set_stylized_texture_slot, stylized_color_slot,
    stylized_color_slot_from_u8, stylized_scalar_slot, stylized_scalar_slot_from_u8,
    stylized_texture_slot, stylized_texture_slot_from_u8, PbrScalarSlot, PbrTextureSlot,
};

#[no_mangle]
pub unsafe extern "C" fn acacia_material_create_unlit(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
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
            UnlitMaterial {
                base_color: [r, g, b, a],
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
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_create_lit(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    shininess: f32,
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
            LitMaterial {
                base_color: [r, g, b, a],
                shininess,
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
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_create_stylized(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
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
            StylizedMaterial {
                base_color: [r, g, b, a],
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
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_color(
    id_lo: u64,
    id_hi: u64,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() || out_a.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(base_color) = material_base_color(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_r = base_color[0];
            *out_g = base_color[1];
            *out_b = base_color[2];
            *out_a = base_color[3];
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
pub unsafe extern "C" fn acacia_material_set_color(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_base_color(store, mat_id, [r, g, b, a]) {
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

/// # Safety
///
/// `out_mode` and `out_cutoff` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_alpha_mode(
    id_lo: u64,
    id_hi: u64,
    out_mode: *mut u8,
    out_cutoff: *mut f32,
) -> StatusCode {
    if out_mode.is_null() || out_cutoff.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(info) = store.pass_info(mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            match info.alpha_mode {
                AlphaMode::Opaque => {
                    *out_mode = 0;
                    *out_cutoff = 0.0;
                }
                AlphaMode::Cutoff(c) => {
                    *out_mode = 1;
                    *out_cutoff = c;
                }
                AlphaMode::Blend => {
                    *out_mode = 2;
                    *out_cutoff = 0.0;
                }
            }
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
pub unsafe extern "C" fn acacia_material_set_alpha_mode(
    id_lo: u64,
    id_hi: u64,
    mode: u8,
    cutoff: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    let alpha_mode = match mode {
        0 => AlphaMode::Opaque,
        1 => AlphaMode::Cutoff(cutoff),
        2 => AlphaMode::Blend,
        _ => {
            set_last_error("invalid alpha mode value");
            return StatusCode::InvalidArgument;
        }
    };
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_alpha_mode(store, mat_id, alpha_mode) {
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

#[no_mangle]
pub extern "C" fn acacia_material_exists(id_lo: u64, id_hi: u64) -> u8 {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            return 0u8;
        };
        if store.contains(mat_id) {
            1u8
        } else {
            0u8
        }
    })
    .unwrap_or_default()
}

/// # Safety
///
/// `out_kind` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_pipeline_kind(
    id_lo: u64,
    id_hi: u64,
    out_kind: *mut u8,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(info) = store.pass_info(mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_kind = pipeline_kind_to_u8(info.pipeline);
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
pub unsafe extern "C" fn acacia_material_destroy(id_lo: u64, id_hi: u64) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.remove(mat_id) {
            StatusCode::Ok
        } else {
            set_last_error("material not found in store");
            StatusCode::InternalError
        }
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
/// `out_x` and `out_y` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_tiling(
    id_lo: u64,
    id_hi: u64,
    out_x: *mut f32,
    out_y: *mut f32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(tiling) = material_tiling(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_x = tiling[0];
            *out_y = tiling[1];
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
pub unsafe extern "C" fn acacia_material_set_tiling(
    id_lo: u64,
    id_hi: u64,
    x: f32,
    y: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_tiling(store, mat_id, [x, y]) {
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

/// # Safety
///
/// `out_x` and `out_y` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_offset(
    id_lo: u64,
    id_hi: u64,
    out_x: *mut f32,
    out_y: *mut f32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(offset) = material_offset(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_x = offset[0];
            *out_y = offset[1];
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
pub unsafe extern "C" fn acacia_material_set_offset(
    id_lo: u64,
    id_hi: u64,
    x: f32,
    y: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_offset(store, mat_id, [x, y]) {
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

/// # Safety
///
/// `out_shininess` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_shininess(
    id_lo: u64,
    id_hi: u64,
    out_shininess: *mut f32,
) -> StatusCode {
    if out_shininess.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_shininess = mat.shininess;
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
pub unsafe extern "C" fn acacia_material_set_shininess(
    id_lo: u64,
    id_hi: u64,
    shininess: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        mat.shininess = shininess;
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

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_asset_id: *mut u8,
) -> StatusCode {
    if out_asset_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_texture_slot_from_u8(slot) else {
        set_last_error("invalid stylized texture slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.get::<StylizedMaterial>(mat_id).is_none() {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        }
        let bytes = stylized_texture_slot(store, mat_id, slot)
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

/// # Safety
///
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(slot) = stylized_texture_slot_from_u8(slot) else {
        set_last_error("invalid stylized texture slot");
        return StatusCode::InvalidArgument;
    };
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
        if !set_stylized_texture_slot(store, mat_id, slot, texture) {
            set_last_error("Stylized material not found in store");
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
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() || out_a.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_color_slot_from_u8(slot) else {
        set_last_error("invalid stylized color slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(color) = stylized_color_slot(store, mat_id, slot) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_r = color[0];
            *out_g = color[1];
            *out_b = color[2];
            *out_a = color[3];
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

#[no_mangle]
pub extern "C" fn acacia_material_set_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let Some(slot) = stylized_color_slot_from_u8(slot) else {
        set_last_error("invalid stylized color slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_stylized_color_slot(store, mat_id, slot, [r, g, b, a]) {
            set_last_error("Stylized material not found in store");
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
pub unsafe extern "C" fn acacia_material_get_stylized_scalar(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
        set_last_error("invalid stylized scalar slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(value) = stylized_scalar_slot(store, mat_id, slot) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_value = value;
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

#[no_mangle]
pub extern "C" fn acacia_material_set_stylized_scalar(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    value: f32,
) -> StatusCode {
    let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
        set_last_error("invalid stylized scalar slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_stylized_scalar_slot(store, mat_id, slot, value) {
            set_last_error("Stylized material not found in store");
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
pub unsafe extern "C" fn acacia_material_get_stylized_double_sided(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut u8,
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
        let Some(mat) = store.get::<StylizedMaterial>(mat_id) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_value = u8::from(mat.double_sided);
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

#[no_mangle]
pub extern "C" fn acacia_material_set_stylized_double_sided(
    id_lo: u64,
    id_hi: u64,
    value: u8,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        mat.double_sided = value != 0;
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
/// `out_handle` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_base_runtime_texture(
    id_lo: u64,
    id_hi: u64,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(texture) = material_base_runtime_texture(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_handle = texture.unwrap_or(0);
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
/// World pointer must be set. Passing zero clears the runtime texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_base_runtime_texture(
    id_lo: u64,
    id_hi: u64,
    handle: u64,
) -> StatusCode {
    let texture = (handle != 0).then_some(handle);
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_base_runtime_texture(store, mat_id, texture) {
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

/// # Safety
///
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_emissive(
    id_lo: u64,
    id_hi: u64,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() {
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
            *out_r = mat.emissive_color[0];
            *out_g = mat.emissive_color[1];
            *out_b = mat.emissive_color[2];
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
pub unsafe extern "C" fn acacia_material_set_emissive(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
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
        mat.emissive_color = [r, g, b];
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "material/tests.rs"]
mod tests;
