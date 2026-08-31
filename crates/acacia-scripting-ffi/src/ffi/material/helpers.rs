use acacia_scripting_core::StatusCode;

use acacia_core::AssetId;
use acacia_gpu::{Handle as GpuHandle, RuntimeTexture};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_material::{
    AlphaMode, LitMaterial, MaterialPipelineKind, MaterialStore, PbrMaterial, StylizedMaterial,
    UnlitMaterial,
};
use acacia_render3d::MaterialId;

pub(super) fn material_id_from_halves(lo: u64, hi: u64) -> MaterialId {
    let uuid_u128 = (hi as u128) << 64 | (lo as u128);
    MaterialId(AssetId::from_uuid(uuid::Uuid::from_u128(uuid_u128)))
}

pub(super) unsafe fn asset_id_from_ptr(ptr: *const u8) -> Result<Option<AssetId>, StatusCode> {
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

pub(super) fn pipeline_kind_to_u8(kind: MaterialPipelineKind) -> u8 {
    match kind {
        MaterialPipelineKind::Unlit => 0,
        MaterialPipelineKind::Lit => 1,
        MaterialPipelineKind::Pbr => 2,
        MaterialPipelineKind::Stylized => 3,
    }
}

pub(super) fn material_base_color(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 4]> {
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

pub(super) fn material_base_texture(
    store: &MaterialStore,
    mat_id: MaterialId,
) -> Option<Option<AssetId>> {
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

pub(super) fn material_base_runtime_texture(
    store: &MaterialStore,
    mat_id: MaterialId,
) -> Option<Option<u64>> {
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

pub(super) fn set_material_base_texture(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    texture: Option<AssetId>,
) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Texture>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Texture>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Texture>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.albedo_texture = texture.map(Handle::<Texture>::new);
        mat.albedo_runtime_texture = None;
        return true;
    }
    false
}

pub(super) fn set_material_base_runtime_texture(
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
pub(super) enum PbrTextureSlot {
    Normal,
    MetallicRoughness,
    Occlusion,
    Emissive,
}

pub(super) fn pbr_texture_slot(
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

pub(super) fn set_pbr_texture_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: PbrTextureSlot,
    texture: Option<AssetId>,
) -> bool {
    let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
        return false;
    };
    let texture = texture.map(Handle::<Texture>::new);
    match slot {
        PbrTextureSlot::Normal => mat.normal_texture = texture,
        PbrTextureSlot::MetallicRoughness => mat.metallic_roughness_texture = texture,
        PbrTextureSlot::Occlusion => mat.occlusion_texture = texture,
        PbrTextureSlot::Emissive => mat.emissive_texture = texture,
    }
    true
}

#[derive(Clone, Copy)]
pub(super) enum PbrScalarSlot {
    NormalScale,
    OcclusionStrength,
    EmissiveStrength,
}

pub(super) fn pbr_scalar_slot(
    store: &MaterialStore,
    mat_id: MaterialId,
    slot: PbrScalarSlot,
) -> Option<f32> {
    let mat = store.get::<PbrMaterial>(mat_id)?;
    Some(match slot {
        PbrScalarSlot::NormalScale => mat.normal_scale,
        PbrScalarSlot::OcclusionStrength => mat.occlusion_strength,
        PbrScalarSlot::EmissiveStrength => mat.emissive_strength,
    })
}

pub(super) fn set_pbr_scalar_slot(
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
pub(super) enum StylizedTextureSlot {
    Normal,
    Shade,
    ShadeMask,
    Matcap,
    MatcapMask,
    RimMask,
    OutlineMask,
}

pub(super) fn stylized_texture_slot_from_u8(value: u8) -> Option<StylizedTextureSlot> {
    match value {
        0 => Some(StylizedTextureSlot::Normal),
        1 => Some(StylizedTextureSlot::Shade),
        2 => Some(StylizedTextureSlot::ShadeMask),
        3 => Some(StylizedTextureSlot::Matcap),
        4 => Some(StylizedTextureSlot::MatcapMask),
        5 => Some(StylizedTextureSlot::RimMask),
        6 => Some(StylizedTextureSlot::OutlineMask),
        _ => None,
    }
}

pub(super) fn stylized_texture_slot(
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
        StylizedTextureSlot::RimMask => mat.rim_mask_texture.as_ref().map(Handle::id),
        StylizedTextureSlot::OutlineMask => mat.outline_mask_texture.as_ref().map(Handle::id),
    }
}

pub(super) fn set_stylized_texture_slot(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    slot: StylizedTextureSlot,
    texture: Option<AssetId>,
) -> bool {
    let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
        return false;
    };
    let texture = texture.map(Handle::<Texture>::new);
    match slot {
        StylizedTextureSlot::Normal => mat.normal_texture = texture,
        StylizedTextureSlot::Shade => mat.shade_texture = texture,
        StylizedTextureSlot::ShadeMask => mat.shade_mask_texture = texture,
        StylizedTextureSlot::Matcap => mat.matcap_texture = texture,
        StylizedTextureSlot::MatcapMask => mat.matcap_mask_texture = texture,
        StylizedTextureSlot::RimMask => mat.rim_mask_texture = texture,
        StylizedTextureSlot::OutlineMask => mat.outline_mask_texture = texture,
    }
    true
}

#[derive(Clone, Copy)]
pub(super) enum StylizedColorSlot {
    Shade,
    Rim,
    Outline,
}

pub(super) fn stylized_color_slot_from_u8(value: u8) -> Option<StylizedColorSlot> {
    match value {
        0 => Some(StylizedColorSlot::Shade),
        1 => Some(StylizedColorSlot::Rim),
        2 => Some(StylizedColorSlot::Outline),
        _ => None,
    }
}

pub(super) fn stylized_color_slot(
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

pub(super) fn set_stylized_color_slot(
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
pub(super) enum StylizedScalarSlot {
    ShadowStrength,
    ShadowThreshold,
    ShadowSoftness,
    MatcapStrength,
    RimStrength,
    RimWidth,
    OutlineWidth,
}

pub(super) fn stylized_scalar_slot_from_u8(value: u8) -> Option<StylizedScalarSlot> {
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

pub(super) fn stylized_scalar_slot(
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

pub(super) fn set_stylized_scalar_slot(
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

pub(super) fn set_material_base_color(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    color: [f32; 4],
) -> bool {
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

pub(super) fn set_material_alpha_mode(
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

pub(super) fn material_tiling(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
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

pub(super) fn set_material_tiling(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    tiling: [f32; 2],
) -> bool {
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

pub(super) fn material_offset(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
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

pub(super) fn set_material_offset(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    offset: [f32; 2],
) -> bool {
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
