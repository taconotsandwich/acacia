use crate::ffi_types::FfiLight;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value, overlay_update_value};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingCamera3D {
    pub lens_field_of_view: f32,
    pub aspect: f32,
    pub orthographic_size: f32,
    pub lens_near_clip: f32,
    pub lens_far_clip: f32,
    pub clear_color_r: f32,
    pub clear_color_g: f32,
    pub clear_color_b: f32,
    pub clear_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub exposure_ev100: f32,
    pub exposure_compensation: f32,
    pub exposure_min_ev100: f32,
    pub exposure_max_ev100: f32,
    pub exposure_dark_to_light_speed: f32,
    pub exposure_light_to_dark_speed: f32,
    pub exposure_low_percent: f32,
    pub exposure_high_percent: f32,
    pub lens_sensor_height: f32,
    pub lens_aperture: f32,
    pub lens_focus_distance: f32,
    pub lens_blade_rotation: f32,
    pub shutter_time: f32,
    pub iso: f32,
    pub priority: i32,
    pub target_texture: u64,
    pub zone_anchor: Option<Entity>,
    pub culling_mask: u32,
    pub lens_blade_count: u32,
    pub zone_layers: u32,
    pub projection_type: u8,
    pub clear_mode: u8,
    pub render_type: u8,
    pub exposure_mode: u8,
    pub environment_effects: u8,
    pub has_exposure_mode: u8,
    pub exposure_metering: u8,
    pub renderer_id: [u8; 16],
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingMeshRenderer {
    pub material: Option<[u8; 16]>,
    pub sort_order: Option<u16>,
    pub sort_layer: Option<u8>,
    pub casts_shadows: Option<u8>,
    pub global_illumination: Option<u8>,
    pub lightmap_scale: Option<f32>,
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: u16,
    pub sort_layer: u8,
}

pub fn overlay_record_camera(entity: Entity, value: PendingCamera3D) {
    overlay_record_value(entity, "acacia.camera3d", value);
}

pub fn overlay_get_camera(entity: Entity) -> Option<PendingCamera3D> {
    overlay_get_value(entity, "acacia.camera3d")
}

pub fn overlay_record_light(entity: Entity, value: FfiLight) {
    overlay_record_value(entity, "acacia.light3d", value);
}

pub fn overlay_get_light(entity: Entity) -> Option<FfiLight> {
    overlay_get_value(entity, "acacia.light3d")
}

pub fn overlay_record_decal(entity: Entity, value: PendingDecal) {
    overlay_record_value(entity, "acacia.decal", value);
}

pub fn overlay_get_decal(entity: Entity) -> Option<PendingDecal> {
    overlay_get_value(entity, "acacia.decal")
}

pub fn overlay_record_billboard_renderer(entity: Entity, value: PendingBillboardRenderer) {
    overlay_record_value(entity, "acacia.billboard_renderer", value);
}

pub fn overlay_get_billboard_renderer(entity: Entity) -> Option<PendingBillboardRenderer> {
    overlay_get_value(entity, "acacia.billboard_renderer")
}

pub fn overlay_record_mesh_filter(entity: Entity, value: [u8; 16]) {
    overlay_record_value(entity, "acacia.mesh_filter", value);
}

pub fn overlay_get_mesh_filter(entity: Entity) -> Option<[u8; 16]> {
    overlay_get_value(entity, "acacia.mesh_filter")
}

pub fn overlay_record_mesh_renderer(
    entity: Entity,
    material: [u8; 16],
    sort_order: u16,
    sort_layer: u8,
    casts_shadows: u8,
    global_illumination: u8,
    lightmap_scale: f32,
) {
    overlay_update_value::<PendingMeshRenderer>(entity, "acacia.mesh_renderer", |pending| {
        pending.material = Some(material);
        pending.sort_order = Some(sort_order);
        pending.sort_layer = Some(sort_layer);
        pending.casts_shadows = Some(casts_shadows);
        pending.global_illumination = Some(global_illumination);
        pending.lightmap_scale = Some(lightmap_scale);
    });
}

pub fn overlay_record_mesh_renderer_color(entity: Entity, color: [f32; 4]) {
    overlay_update_value::<PendingMeshRenderer>(entity, "acacia.mesh_renderer", |pending| {
        pending.color = Some(color);
    });
}

pub fn overlay_get_mesh_renderer(entity: Entity) -> Option<PendingMeshRenderer> {
    overlay_get_value(entity, "acacia.mesh_renderer")
}
