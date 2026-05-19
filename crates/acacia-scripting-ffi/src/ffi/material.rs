use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use acacia_core::AssetId;
use acacia_gpu::{Handle as GpuHandle, RuntimeTexture};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_material::{
    AlphaMode, LitMaterial, MaterialPipelineKind, MaterialStore, PbrMaterial, StylizedMaterial,
    UnlitMaterial,
};
use acacia_render::MaterialId;

fn material_id_from_halves(lo: u64, hi: u64) -> MaterialId {
    let uuid_u128 = (hi as u128) << 64 | (lo as u128);
    MaterialId(AssetId::from_uuid(uuid::Uuid::from_u128(uuid_u128)))
}

unsafe fn asset_id_from_ptr(ptr: *const u8) -> Result<Option<AssetId>, StatusCode> {
    if ptr.is_null() {
        return Err(StatusCode::InvalidArgument);
    }

    let bytes = std::slice::from_raw_parts(ptr, 16);
    if bytes.iter().all(|b| *b == 0) {
        return Ok(None);
    }

    Ok(Some(AssetId::from_uuid(uuid::Uuid::from_bytes(
        bytes.try_into().unwrap(),
    ))))
}

fn pipeline_kind_to_u8(kind: MaterialPipelineKind) -> u8 {
    match kind {
        MaterialPipelineKind::Unlit => 0,
        MaterialPipelineKind::Lit => 1,
        MaterialPipelineKind::Pbr => 2,
        MaterialPipelineKind::Stylized => 3,
    }
}

fn material_base_color(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 4]> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.base_color);
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.base_color);
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.base_color);
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.base_color);
    }
    None
}

fn material_base_texture(store: &MaterialStore, mat_id: MaterialId) -> Option<Option<AssetId>> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.albedo_texture.as_ref().map(Handle::id));
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.albedo_texture.as_ref().map(Handle::id));
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.albedo_texture.as_ref().map(Handle::id));
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.albedo_texture.as_ref().map(Handle::id));
    }
    None
}

fn material_base_runtime_texture(store: &MaterialStore, mat_id: MaterialId) -> Option<Option<u64>> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.albedo_runtime_texture.map(|texture| texture.to_bits()));
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.albedo_runtime_texture.map(|texture| texture.to_bits()));
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.albedo_runtime_texture.map(|texture| texture.to_bits()));
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.albedo_runtime_texture.map(|texture| texture.to_bits()));
    }
    None
}

fn set_material_base_texture(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    texture: Option<AssetId>,
) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Image>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Image>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Image>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Image>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    false
}

fn set_material_base_runtime_texture(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    texture: Option<u64>,
) -> bool {
    let texture = texture.map(|bits| unsafe { GpuHandle::<RuntimeTexture>::from_bits(bits) });
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.albedo_texture = None;
        mat.albedo_runtime_texture = texture;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.albedo_texture = None;
        mat.albedo_runtime_texture = texture;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.albedo_texture = None;
        mat.albedo_runtime_texture = texture;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.albedo_texture = None;
        mat.albedo_runtime_texture = texture;
        return true;
    }
    false
}

#[derive(Clone, Copy)]
enum PbrTextureSlot {
    Normal,
    MetallicRoughness,
    Occlusion,
    Emissive,
}

fn pbr_texture_slot(
    store: &MaterialStore,
    mat_id: MaterialId,
    slot: PbrTextureSlot,
) -> Option<AssetId> {
    let mat = store.get::<PbrMaterial>(mat_id)?;
    match slot {
        PbrTextureSlot::Normal => mat.normal_texture.as_ref().map(Handle::id),
        PbrTextureSlot::MetallicRoughness => {
            mat.metallic_roughness_texture.as_ref().map(Handle::id)
        }
        PbrTextureSlot::Occlusion => mat.occlusion_texture.as_ref().map(Handle::id),
        PbrTextureSlot::Emissive => mat.emissive_texture.as_ref().map(Handle::id),
    }
}

fn set_pbr_texture_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: PbrTextureSlot,
    texture: Option<AssetId>,
) -> bool {
    let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
        return false;
    };
    let texture = texture.map(Handle::<Image>::new);
    match slot {
        PbrTextureSlot::Normal => mat.normal_texture = texture,
        PbrTextureSlot::MetallicRoughness => mat.metallic_roughness_texture = texture,
        PbrTextureSlot::Occlusion => mat.occlusion_texture = texture,
        PbrTextureSlot::Emissive => mat.emissive_texture = texture,
    }
    true
}

#[derive(Clone, Copy)]
enum PbrScalarSlot {
    NormalScale,
    OcclusionStrength,
    EmissiveStrength,
}

fn pbr_scalar_slot(store: &MaterialStore, mat_id: MaterialId, slot: PbrScalarSlot) -> Option<f32> {
    let mat = store.get::<PbrMaterial>(mat_id)?;
    Some(match slot {
        PbrScalarSlot::NormalScale => mat.normal_scale,
        PbrScalarSlot::OcclusionStrength => mat.occlusion_strength,
        PbrScalarSlot::EmissiveStrength => mat.emissive_strength,
    })
}

fn set_pbr_scalar_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: PbrScalarSlot,
    value: f32,
) -> bool {
    let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
        return false;
    };
    match slot {
        PbrScalarSlot::NormalScale => mat.normal_scale = value,
        PbrScalarSlot::OcclusionStrength => mat.occlusion_strength = value,
        PbrScalarSlot::EmissiveStrength => mat.emissive_strength = value,
    }
    true
}

#[derive(Clone, Copy)]
enum StylizedTextureSlot {
    Normal,
    Shade,
    ShadeMask,
    Matcap,
    MatcapMask,
}

fn stylized_texture_slot_from_u8(value: u8) -> Option<StylizedTextureSlot> {
    match value {
        0 => Some(StylizedTextureSlot::Normal),
        1 => Some(StylizedTextureSlot::Shade),
        2 => Some(StylizedTextureSlot::ShadeMask),
        3 => Some(StylizedTextureSlot::Matcap),
        4 => Some(StylizedTextureSlot::MatcapMask),
        _ => None,
    }
}

fn stylized_texture_slot(
    store: &MaterialStore,
    mat_id: MaterialId,
    slot: StylizedTextureSlot,
) -> Option<AssetId> {
    let mat = store.get::<StylizedMaterial>(mat_id)?;
    match slot {
        StylizedTextureSlot::Normal => mat.normal_texture.as_ref().map(Handle::id),
        StylizedTextureSlot::Shade => mat.shade_texture.as_ref().map(Handle::id),
        StylizedTextureSlot::ShadeMask => mat.shade_mask_texture.as_ref().map(Handle::id),
        StylizedTextureSlot::Matcap => mat.matcap_texture.as_ref().map(Handle::id),
        StylizedTextureSlot::MatcapMask => mat.matcap_mask_texture.as_ref().map(Handle::id),
    }
}

fn set_stylized_texture_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: StylizedTextureSlot,
    texture: Option<AssetId>,
) -> bool {
    let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
        return false;
    };
    let texture = texture.map(Handle::<Image>::new);
    match slot {
        StylizedTextureSlot::Normal => mat.normal_texture = texture,
        StylizedTextureSlot::Shade => mat.shade_texture = texture,
        StylizedTextureSlot::ShadeMask => mat.shade_mask_texture = texture,
        StylizedTextureSlot::Matcap => mat.matcap_texture = texture,
        StylizedTextureSlot::MatcapMask => mat.matcap_mask_texture = texture,
    }
    true
}

#[derive(Clone, Copy)]
enum StylizedColorSlot {
    Shade,
    Rim,
    Outline,
}

fn stylized_color_slot_from_u8(value: u8) -> Option<StylizedColorSlot> {
    match value {
        0 => Some(StylizedColorSlot::Shade),
        1 => Some(StylizedColorSlot::Rim),
        2 => Some(StylizedColorSlot::Outline),
        _ => None,
    }
}

fn stylized_color_slot(
    store: &MaterialStore,
    mat_id: MaterialId,
    slot: StylizedColorSlot,
) -> Option<[f32; 4]> {
    let mat = store.get::<StylizedMaterial>(mat_id)?;
    Some(match slot {
        StylizedColorSlot::Shade => mat.shade_color,
        StylizedColorSlot::Rim => mat.rim_color,
        StylizedColorSlot::Outline => mat.outline_color,
    })
}

fn set_stylized_color_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: StylizedColorSlot,
    color: [f32; 4],
) -> bool {
    let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
        return false;
    };
    match slot {
        StylizedColorSlot::Shade => mat.shade_color = color,
        StylizedColorSlot::Rim => mat.rim_color = color,
        StylizedColorSlot::Outline => mat.outline_color = color,
    }
    true
}

#[derive(Clone, Copy)]
enum StylizedScalarSlot {
    ShadowStrength,
    ShadowThreshold,
    ShadowSoftness,
    MatcapStrength,
    RimStrength,
    RimWidth,
    OutlineWidth,
}

fn stylized_scalar_slot_from_u8(value: u8) -> Option<StylizedScalarSlot> {
    match value {
        0 => Some(StylizedScalarSlot::ShadowStrength),
        1 => Some(StylizedScalarSlot::ShadowThreshold),
        2 => Some(StylizedScalarSlot::ShadowSoftness),
        3 => Some(StylizedScalarSlot::MatcapStrength),
        4 => Some(StylizedScalarSlot::RimStrength),
        5 => Some(StylizedScalarSlot::RimWidth),
        6 => Some(StylizedScalarSlot::OutlineWidth),
        _ => None,
    }
}

fn stylized_scalar_slot(
    store: &MaterialStore,
    mat_id: MaterialId,
    slot: StylizedScalarSlot,
) -> Option<f32> {
    let mat = store.get::<StylizedMaterial>(mat_id)?;
    Some(match slot {
        StylizedScalarSlot::ShadowStrength => mat.shadow_strength,
        StylizedScalarSlot::ShadowThreshold => mat.shadow_threshold,
        StylizedScalarSlot::ShadowSoftness => mat.shadow_softness,
        StylizedScalarSlot::MatcapStrength => mat.matcap_strength,
        StylizedScalarSlot::RimStrength => mat.rim_strength,
        StylizedScalarSlot::RimWidth => mat.rim_width,
        StylizedScalarSlot::OutlineWidth => mat.outline_width,
    })
}

fn set_stylized_scalar_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: StylizedScalarSlot,
    value: f32,
) -> bool {
    let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
        return false;
    };
    match slot {
        StylizedScalarSlot::ShadowStrength => mat.shadow_strength = value,
        StylizedScalarSlot::ShadowThreshold => mat.shadow_threshold = value,
        StylizedScalarSlot::ShadowSoftness => mat.shadow_softness = value,
        StylizedScalarSlot::MatcapStrength => mat.matcap_strength = value,
        StylizedScalarSlot::RimStrength => mat.rim_strength = value,
        StylizedScalarSlot::RimWidth => mat.rim_width = value,
        StylizedScalarSlot::OutlineWidth => mat.outline_width = value,
    }
    true
}

fn set_material_base_color(store: &mut MaterialStore, mat_id: MaterialId, color: [f32; 4]) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.base_color = color;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.base_color = color;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.base_color = color;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.base_color = color;
        return true;
    }
    false
}

fn set_material_alpha_mode(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    alpha_mode: AlphaMode,
) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.alpha_mode = alpha_mode;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.alpha_mode = alpha_mode;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.alpha_mode = alpha_mode;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.alpha_mode = alpha_mode;
        return true;
    }
    false
}

fn material_tiling(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.tiling);
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.tiling);
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.tiling);
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.tiling);
    }
    None
}

fn set_material_tiling(store: &mut MaterialStore, mat_id: MaterialId, tiling: [f32; 2]) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.tiling = tiling;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.tiling = tiling;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.tiling = tiling;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.tiling = tiling;
        return true;
    }
    false
}

fn material_offset(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.offset);
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.offset);
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.offset);
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.offset);
    }
    None
}

fn set_material_offset(store: &mut MaterialStore, mat_id: MaterialId, offset: [f32; 2]) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.offset = offset;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.offset = offset;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.offset = offset;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.offset = offset;
        return true;
    }
    false
}

/// # Safety
///
/// World pointer must be set.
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
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.insert_resource(MaterialStore::new());
        world
    }

    #[test]
    fn create_and_get_color() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_unlit(lo, hi, 1.0, 0.0, 0.0, 1.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(r, 1.0);
        assert_eq!(g, 0.0);
        assert_eq!(b, 0.0);
        assert_eq!(a, 1.0);

        clear_world_ptr();
    }

    #[test]
    fn set_color() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status = unsafe { acacia_material_set_color(lo, hi, 0.0, 1.0, 0.0, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(g, 1.0);
        assert_eq!(a, 0.5);

        clear_world_ptr();
    }

    #[test]
    fn base_texture_round_trip_and_clear() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;
        let texture_id = uuid::Uuid::new_v4();

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status =
            unsafe { acacia_material_set_base_texture(lo, hi, texture_id.as_bytes().as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [0u8; 16];
        let status = unsafe { acacia_material_get_base_texture(lo, hi, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, *texture_id.as_bytes());

        let empty = [0u8; 16];
        let status = unsafe { acacia_material_set_base_texture(lo, hi, empty.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_get_base_texture(lo, hi, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, empty);

        clear_world_ptr();
    }

    #[test]
    fn pbr_texture_slots_round_trip_and_clear() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };

        let normal = uuid::Uuid::new_v4();
        let metallic_roughness = uuid::Uuid::new_v4();
        let occlusion = uuid::Uuid::new_v4();
        let emissive = uuid::Uuid::new_v4();

        assert_eq!(
            unsafe { acacia_material_set_normal_texture(lo, hi, normal.as_bytes().as_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe {
                acacia_material_set_metallic_roughness_texture(
                    lo,
                    hi,
                    metallic_roughness.as_bytes().as_ptr(),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_material_set_occlusion_texture(lo, hi, occlusion.as_bytes().as_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_material_set_emissive_texture(lo, hi, emissive.as_bytes().as_ptr()) },
            StatusCode::Ok
        );

        let mut out = [0u8; 16];
        assert_eq!(
            unsafe { acacia_material_get_normal_texture(lo, hi, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, *normal.as_bytes());
        assert_eq!(
            unsafe { acacia_material_get_metallic_roughness_texture(lo, hi, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, *metallic_roughness.as_bytes());
        assert_eq!(
            unsafe { acacia_material_get_occlusion_texture(lo, hi, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, *occlusion.as_bytes());
        assert_eq!(
            unsafe { acacia_material_get_emissive_texture(lo, hi, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, *emissive.as_bytes());

        let empty = [0u8; 16];
        assert_eq!(
            unsafe { acacia_material_set_occlusion_texture(lo, hi, empty.as_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_material_get_occlusion_texture(lo, hi, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, empty);

        clear_world_ptr();
    }

    #[test]
    fn pbr_scalar_texture_factors_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };

        assert_eq!(
            acacia_material_set_normal_scale(lo, hi, 0.75),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_material_set_occlusion_strength(lo, hi, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_material_set_emissive_strength(lo, hi, 2.0),
            StatusCode::Ok
        );

        let mut value = 0.0f32;
        assert_eq!(
            unsafe { acacia_material_get_normal_scale(lo, hi, &mut value as *mut f32) },
            StatusCode::Ok
        );
        assert_eq!(value, 0.75);
        assert_eq!(
            unsafe { acacia_material_get_occlusion_strength(lo, hi, &mut value as *mut f32) },
            StatusCode::Ok
        );
        assert_eq!(value, 0.5);
        assert_eq!(
            unsafe { acacia_material_get_emissive_strength(lo, hi, &mut value as *mut f32) },
            StatusCode::Ok
        );
        assert_eq!(value, 2.0);

        clear_world_ptr();
    }

    #[test]
    fn alpha_mode_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 1, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut mode = 0u8;
        let mut cutoff = 0.0f32;
        let status = unsafe { acacia_material_get_alpha_mode(lo, hi, &mut mode, &mut cutoff) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(mode, 1);
        assert_eq!(cutoff, 0.5);

        clear_world_ptr();
    }

    #[test]
    fn pbr_material_uses_common_color_and_alpha_api() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let status = unsafe { acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((r, g, b, a), (0.2, 0.4, 0.6, 0.8));

        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 1, 0.35) };
        assert_eq!(status, StatusCode::Ok);

        let mut mode = 0u8;
        let mut cutoff = 0.0f32;
        let status = unsafe { acacia_material_get_alpha_mode(lo, hi, &mut mode, &mut cutoff) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(mode, 1);
        assert_eq!(cutoff, 0.35);

        clear_world_ptr();
    }

    #[test]
    fn lit_material_uses_common_api_and_shininess() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_lit(lo, hi, 1.0, 0.5, 0.25, 1.0, 16.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut kind = 255u8;
        let status = unsafe { acacia_material_get_pipeline_kind(lo, hi, &mut kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(kind, 1);

        let status = unsafe { acacia_material_set_color(lo, hi, 0.2, 0.4, 0.6, 0.8) };
        assert_eq!(status, StatusCode::Ok);

        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(lo, hi, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((r, g, b, a), (0.2, 0.4, 0.6, 0.8));

        let status = unsafe { acacia_material_set_tiling(lo, hi, 2.0, 3.0) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_set_offset(lo, hi, 0.25, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((x, y), (2.0, 3.0));
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((x, y), (0.25, 0.5));

        let mut shininess = 0.0f32;
        let status = unsafe { acacia_material_get_shininess(lo, hi, &mut shininess) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(shininess, 16.0);
        let status = unsafe { acacia_material_set_shininess(lo, hi, 48.0) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_material_get_shininess(lo, hi, &mut shininess) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(shininess, 48.0);

        clear_world_ptr();
    }

    #[test]
    fn material_pipeline_kind_reports_native_kind() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let unlit_uuid = uuid::Uuid::new_v4();
        let unlit_lo = unlit_uuid.as_u128() as u64;
        let unlit_hi = (unlit_uuid.as_u128() >> 64) as u64;
        unsafe { acacia_material_create_unlit(unlit_lo, unlit_hi, 1.0, 1.0, 1.0, 1.0) };

        let pbr_uuid = uuid::Uuid::new_v4();
        let pbr_lo = pbr_uuid.as_u128() as u64;
        let pbr_hi = (pbr_uuid.as_u128() >> 64) as u64;
        unsafe { acacia_material_create_pbr(pbr_lo, pbr_hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5) };

        let mut unlit_kind = 255u8;
        let status =
            unsafe { acacia_material_get_pipeline_kind(unlit_lo, unlit_hi, &mut unlit_kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(unlit_kind, 0);

        let mut pbr_kind = 255u8;
        let status = unsafe { acacia_material_get_pipeline_kind(pbr_lo, pbr_hi, &mut pbr_kind) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(pbr_kind, 2);

        clear_world_ptr();
    }

    #[test]
    fn exists_and_destroy() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        assert_eq!(acacia_material_exists(lo, hi), 0);
        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        assert_eq!(acacia_material_exists(lo, hi), 1);

        let status = unsafe { acacia_material_destroy(lo, hi) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_material_exists(lo, hi), 0);

        clear_world_ptr();
    }

    #[test]
    fn create_duplicate_fails() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        let status = unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        assert_eq!(status, StatusCode::Ok);

        let status = unsafe { acacia_material_create_unlit(lo, hi, 0.0, 0.0, 0.0, 1.0) };
        assert_eq!(status, StatusCode::AlreadyExists);

        clear_world_ptr();
    }

    #[test]
    fn get_color_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let status = unsafe {
            acacia_material_get_color(
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_color_no_world() {
        clear_world_ptr();
        let mut r = 0.0f32;
        let mut g = 0.0f32;
        let mut b = 0.0f32;
        let mut a = 0.0f32;
        let status = unsafe { acacia_material_get_color(0, 0, &mut r, &mut g, &mut b, &mut a) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn invalid_alpha_mode() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };
        let status = unsafe { acacia_material_set_alpha_mode(lo, hi, 99, 0.0) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn tiling_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_tiling(lo, hi, 2.0, 3.0) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 2.0);
        assert_eq!(y, 3.0);

        clear_world_ptr();
    }

    #[test]
    fn offset_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let status = unsafe { acacia_material_set_offset(lo, hi, 0.25, 0.5) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 0.25);
        assert_eq!(y, 0.5);

        clear_world_ptr();
    }

    #[test]
    fn tiling_defaults_to_one_one() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let status = unsafe { acacia_material_get_tiling(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 1.0);
        assert_eq!(y, 1.0);

        clear_world_ptr();
    }

    #[test]
    fn offset_defaults_to_zero_zero() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let uuid = uuid::Uuid::new_v4();
        let lo = uuid.as_u128() as u64;
        let hi = (uuid.as_u128() >> 64) as u64;

        unsafe { acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0) };

        let mut x = 1.0f32;
        let mut y = 1.0f32;
        let status = unsafe { acacia_material_get_offset(lo, hi, &mut x, &mut y) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 0.0);
        assert_eq!(y, 0.0);

        clear_world_ptr();
    }
}
