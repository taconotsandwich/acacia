use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_gpu::RuntimeTexture;
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_material::{AlphaMode, LitMaterial, MaterialStore, PbrMaterial, StylizedMaterial, UnlitMaterial};
use acacia_render3d::MaterialId;
use acacia_rhi::Handle as GpuHandle;

pub(super) fn material_id_from_halves(lo: u64, hi: u64) -> MaterialId {
    MaterialId(AssetId::from_uuid(uuid::Uuid::from_u64_pair(hi, lo)))
}

/// Reads a 16-byte asset id where all zeros means "no asset".
pub(super) fn optional_asset_id(bytes: &[u8; 16]) -> Option<AssetId> {
    (*bytes != [0; 16]).then(|| AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)))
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
    let color = if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        mat.base_color()
    } else if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        mat.base_color()
    } else if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        mat.base_color()
    } else {
        store.get::<StylizedMaterial>(mat_id)?.base_color()
    };
    Some([color.r, color.g, color.b, color.a])
}

pub(super) fn material_base_texture(store: &MaterialStore, mat_id: MaterialId) -> Option<Option<AssetId>> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.albedo_texture().map(Handle::id));
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.albedo_texture().map(Handle::id));
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.albedo_texture().map(Handle::id));
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.albedo_texture().map(Handle::id));
    }
    None
}

pub(super) fn material_base_runtime_texture(store: &MaterialStore, mat_id: MaterialId) -> Option<Option<u64>> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(acacia_material::engine::unlit_base_runtime_texture(mat).map(|texture| texture.value()));
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(acacia_material::engine::lit_base_runtime_texture(mat).map(|texture| texture.value()));
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(acacia_material::engine::pbr_base_runtime_texture(mat).map(|texture| texture.value()));
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(acacia_material::engine::stylized_base_runtime_texture(mat).map(|texture| texture.value()));
    }
    None
}

pub(super) fn set_material_base_texture(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    texture: Option<AssetId>,
) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_albedo_texture(texture.map(Handle::<Texture>::new));
        acacia_material::engine::set_unlit_base_runtime_texture(mat, None);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_albedo_texture(texture.map(Handle::<Texture>::new));
        acacia_material::engine::set_lit_base_runtime_texture(mat, None);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_albedo_texture(texture.map(Handle::<Texture>::new));
        acacia_material::engine::set_pbr_base_runtime_texture(mat, None);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_albedo_texture(texture.map(Handle::<Texture>::new));
        acacia_material::engine::set_stylized_base_runtime_texture(mat, None);
        return true;
    }
    false
}

pub(super) fn set_material_base_runtime_texture(
    store: &mut MaterialStore,
    mat_id: MaterialId,
    texture: Option<u64>,
) -> bool {
    let texture = texture.map(|bits| GpuHandle::<RuntimeTexture>::from_bits(bits).unwrap_or(GpuHandle::PLACEHOLDER));
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_albedo_texture(None);
        acacia_material::engine::set_unlit_base_runtime_texture(mat, texture);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_albedo_texture(None);
        acacia_material::engine::set_lit_base_runtime_texture(mat, texture);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_albedo_texture(None);
        acacia_material::engine::set_pbr_base_runtime_texture(mat, texture);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_albedo_texture(None);
        acacia_material::engine::set_stylized_base_runtime_texture(mat, texture);
        return true;
    }
    false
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
        StylizedTextureSlot::Normal => mat.normal_texture_asset().map(Handle::id),
        StylizedTextureSlot::Shade => mat.shade_texture_asset().map(Handle::id),
        StylizedTextureSlot::ShadeMask => mat.shade_mask_texture_asset().map(Handle::id),
        StylizedTextureSlot::Matcap => mat.matcap_texture_asset().map(Handle::id),
        StylizedTextureSlot::MatcapMask => mat.matcap_mask_texture_asset().map(Handle::id),
        StylizedTextureSlot::RimMask => mat.rim_mask_texture_asset().map(Handle::id),
        StylizedTextureSlot::OutlineMask => mat.outline_mask_texture_asset().map(Handle::id),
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
        StylizedTextureSlot::Normal => mat.set_normal_texture_asset(texture),
        StylizedTextureSlot::Shade => mat.set_shade_texture_asset(texture),
        StylizedTextureSlot::ShadeMask => mat.set_shade_mask_texture_asset(texture),
        StylizedTextureSlot::Matcap => mat.set_matcap_texture_asset(texture),
        StylizedTextureSlot::MatcapMask => mat.set_matcap_mask_texture_asset(texture),
        StylizedTextureSlot::RimMask => mat.set_rim_mask_texture_asset(texture),
        StylizedTextureSlot::OutlineMask => mat.set_outline_mask_texture_asset(texture),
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
    let color = match slot {
        StylizedColorSlot::Shade => mat.shade_color(),
        StylizedColorSlot::Rim => mat.rim_color(),
        StylizedColorSlot::Outline => mat.outline_color(),
    };
    Some([color.r, color.g, color.b, color.a])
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
    let color = acacia_core::Color::new(color[0], color[1], color[2], color[3]);
    match slot {
        StylizedColorSlot::Shade => mat.set_shade_color(color),
        StylizedColorSlot::Rim => mat.set_rim_color(color),
        StylizedColorSlot::Outline => mat.set_outline_color(color),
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

pub(super) fn stylized_scalar_slot(store: &MaterialStore, mat_id: MaterialId, slot: StylizedScalarSlot) -> Option<f32> {
    let mat = store.get::<StylizedMaterial>(mat_id)?;
    Some(match slot {
        StylizedScalarSlot::ShadowStrength => mat.shadow_strength(),
        StylizedScalarSlot::ShadowThreshold => mat.shadow_threshold(),
        StylizedScalarSlot::ShadowSoftness => mat.shadow_softness(),
        StylizedScalarSlot::MatcapStrength => mat.matcap_strength(),
        StylizedScalarSlot::RimStrength => mat.rim_strength(),
        StylizedScalarSlot::RimWidth => mat.rim_width(),
        StylizedScalarSlot::OutlineWidth => mat.outline_width(),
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
        StylizedScalarSlot::ShadowStrength => mat.set_shadow_strength(value),
        StylizedScalarSlot::ShadowThreshold => mat.set_shadow_threshold(value),
        StylizedScalarSlot::ShadowSoftness => mat.set_shadow_softness(value),
        StylizedScalarSlot::MatcapStrength => mat.set_matcap_strength(value),
        StylizedScalarSlot::RimStrength => mat.set_rim_strength(value),
        StylizedScalarSlot::RimWidth => mat.set_rim_width(value),
        StylizedScalarSlot::OutlineWidth => mat.set_outline_width(value),
    }
    true
}

pub(super) fn set_material_base_color(store: &mut MaterialStore, mat_id: MaterialId, color: [f32; 4]) -> bool {
    let color = acacia_core::Color::new(color[0], color[1], color[2], color[3]);
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_base_color(color);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_base_color(color);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_base_color(color);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_base_color(color);
        return true;
    }
    false
}

pub(super) fn set_material_alpha_mode(store: &mut MaterialStore, mat_id: MaterialId, alpha_mode: AlphaMode) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_alpha_mode(alpha_mode);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_alpha_mode(alpha_mode);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_alpha_mode(alpha_mode);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_alpha_mode(alpha_mode);
        return true;
    }
    false
}

pub(super) fn material_tiling(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.tiling());
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.tiling());
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.tiling());
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.tiling());
    }
    None
}

pub(super) fn set_material_tiling(store: &mut MaterialStore, mat_id: MaterialId, tiling: [f32; 2]) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_tiling(tiling);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_tiling(tiling);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_tiling(tiling);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_tiling(tiling);
        return true;
    }
    false
}

pub(super) fn material_offset(store: &MaterialStore, mat_id: MaterialId) -> Option<[f32; 2]> {
    if let Some(mat) = store.get::<UnlitMaterial>(mat_id) {
        return Some(mat.offset());
    }
    if let Some(mat) = store.get::<LitMaterial>(mat_id) {
        return Some(mat.offset());
    }
    if let Some(mat) = store.get::<PbrMaterial>(mat_id) {
        return Some(mat.offset());
    }
    if let Some(mat) = store.get::<StylizedMaterial>(mat_id) {
        return Some(mat.offset());
    }
    None
}

pub(super) fn set_material_offset(store: &mut MaterialStore, mat_id: MaterialId, offset: [f32; 2]) -> bool {
    if let Some(mat) = store.get_mut::<UnlitMaterial>(mat_id) {
        mat.set_offset(offset);
        return true;
    }
    if let Some(mat) = store.get_mut::<LitMaterial>(mat_id) {
        mat.set_offset(offset);
        return true;
    }
    if let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) {
        mat.set_offset(offset);
        return true;
    }
    if let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) {
        mat.set_offset(offset);
        return true;
    }
    false
}
