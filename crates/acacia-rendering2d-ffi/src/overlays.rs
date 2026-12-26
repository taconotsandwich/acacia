use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color, Entity};
use acacia_render2d::{ParallaxLayer, SpriteDrawMode, SpriteFilterMode};
use acacia_scripting_core::script_commands::{overlay_get_value, overlay_record_value, overlay_update_value};
use glam::Vec2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingCamera2D {
    pub zoom: f32,
    pub background_color_r: f32,
    pub background_color_g: f32,
    pub background_color_b: f32,
    pub background_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub target_texture: u64,
    pub zone_anchor: Option<Entity>,
    pub culling_mask: u32,
    pub zone_layers: u32,
    pub priority: i32,
    pub clear_mode: u8,
    pub renderer_id: [u8; 16],
    pub scaling_mode: u8,
    pub framing_mode: u8,
    pub pixel_snap_mode: u8,
    pub reference_width: u32,
    pub reference_height: u32,
    pub upscale_filter: u8,
    pub smooth_camera: u8,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingSpriteRenderer {
    pub present: Option<bool>,
    pub sprite: Option<AssetId>,
    pub color: Option<Color>,
    pub fill: Option<Color>,
    pub flip_x: Option<bool>,
    pub flip_y: Option<bool>,
    pub visible: Option<bool>,
    pub sort_layer: Option<SortLayer>,
    pub sort_order: Option<SortOrder>,
    pub draw_mode: Option<SpriteDrawMode>,
    pub size: Option<Vec2>,
    pub filter_mode: Option<SpriteFilterMode>,
}

pub fn overlay_record_camera_2d(entity: Entity, value: PendingCamera2D) {
    overlay_record_value(entity, "acacia.camera2d", value);
}

pub fn overlay_get_camera_2d(entity: Entity) -> Option<PendingCamera2D> {
    overlay_get_value(entity, "acacia.camera2d")
}

pub fn overlay_record_sprite_renderer_add(entity: Entity, sprite: AssetId) {
    overlay_record_value(
        entity,
        "acacia.sprite_renderer",
        PendingSpriteRenderer {
            present: Some(true),
            sprite: Some(sprite),
            color: Some(Color::WHITE),
            fill: Some(Color::CLEAR),
            flip_x: Some(false),
            flip_y: Some(false),
            visible: Some(true),
            sort_layer: Some(SortLayer::new(0)),
            sort_order: Some(SortOrder::new(0)),
            draw_mode: Some(SpriteDrawMode::Simple),
            size: Some(Vec2::ONE),
            filter_mode: Some(SpriteFilterMode::Atlas),
        },
    );
}

pub fn overlay_record_sprite_renderer_remove(entity: Entity) {
    overlay_record_value(
        entity,
        "acacia.sprite_renderer",
        PendingSpriteRenderer {
            present: Some(false),
            ..Default::default()
        },
    );
}

pub fn overlay_record_sprite_renderer_sprite(entity: Entity, value: AssetId) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.sprite = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_color(entity: Entity, value: Color) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.color = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_fill(entity: Entity, value: Color) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.fill = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_flip_x(entity: Entity, value: bool) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.flip_x = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_flip_y(entity: Entity, value: bool) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.flip_y = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_visible(entity: Entity, value: bool) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.visible = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_sort_layer(entity: Entity, value: SortLayer) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.sort_layer = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_sort_order(entity: Entity, value: SortOrder) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.sort_order = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_draw_mode(entity: Entity, value: SpriteDrawMode) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.draw_mode = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_size(entity: Entity, value: Vec2) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.size = Some(value);
    });
}

pub fn overlay_record_sprite_renderer_filter_mode(entity: Entity, value: SpriteFilterMode) {
    overlay_update_value::<PendingSpriteRenderer>(entity, "acacia.sprite_renderer", |pending| {
        pending.filter_mode = Some(value);
    });
}

pub fn overlay_get_sprite_renderer(entity: Entity) -> Option<PendingSpriteRenderer> {
    overlay_get_value(entity, "acacia.sprite_renderer")
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingParallaxLayer {
    pub layer: Option<ParallaxLayer>,
}

pub fn overlay_record_parallax_layer(entity: Entity, layer: Option<ParallaxLayer>) {
    overlay_record_value(entity, "acacia.parallax_layer", PendingParallaxLayer { layer });
}

pub fn overlay_get_parallax_layer(entity: Entity) -> Option<PendingParallaxLayer> {
    overlay_get_value(entity, "acacia.parallax_layer")
}
