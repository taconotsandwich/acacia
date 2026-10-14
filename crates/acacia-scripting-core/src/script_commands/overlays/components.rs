/// Record a pending whole-camera write into the overlay (from `SetCamera3D`).
#[cfg(feature = "dimension-3d")]
pub fn overlay_record_camera(entity: Entity, camera: PendingCamera3D) {
    CAMERA_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, camera);
    });
}

/// Return this script's pending camera write for `entity`, if any.
#[cfg(feature = "dimension-3d")]
pub fn overlay_get_camera(entity: Entity) -> Option<PendingCamera3D> {
    CAMERA_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-rigidbody write into the overlay (from `SetRigidbody3D`).
#[cfg(feature = "dimension-3d")]
pub fn overlay_record_rigidbody(entity: Entity, rigidbody: FfiRigidbody3D) {
    RIGIDBODY_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, rigidbody);
    });
}

/// Return this script's pending rigidbody write for `entity`, if any.
#[cfg(feature = "dimension-3d")]
pub fn overlay_get_rigidbody(entity: Entity) -> Option<FfiRigidbody3D> {
    RIGIDBODY_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-`Rigidbody2D` write into the overlay (from the 2D
/// `acacia_rigidbody2d_set`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_rigidbody_2d(entity: Entity, rigidbody: PendingRigidbody2D) {
    RIGIDBODY_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, rigidbody);
    });
}

/// Return this script's pending `Rigidbody2D` write for `entity`, if any.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_rigidbody_2d(entity: Entity) -> Option<PendingRigidbody2D> {
    RIGIDBODY_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-`Camera2D` write into the overlay (from the 2D
/// `acacia_camera2d_set`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_camera_2d(entity: Entity, camera: PendingCamera2D) {
    CAMERA_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, camera);
    });
}

/// Return this script's pending `Camera2D` write for `entity`, if any.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_camera_2d(entity: Entity) -> Option<PendingCamera2D> {
    CAMERA_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_add(entity: Entity, sprite: AssetId) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, PendingSpriteRenderer {
            present: Some(true),
            sprite: Some(sprite),
            color: Some([1.0; 4]),
            fill: Some([0.0; 4]),
            flip_x: Some(false),
            flip_y: Some(false),
            visible: Some(true),
            order_in_layer: Some(0),
        });
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_remove(entity: Entity) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, PendingSpriteRenderer {
            present: Some(false),
            ..Default::default()
        });
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_sprite(entity: Entity, sprite: AssetId) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().sprite = Some(sprite);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_color(entity: Entity, color: [f32; 4]) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().color = Some(color);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_fill(entity: Entity, fill: [f32; 4]) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().fill = Some(fill);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_flip_x(entity: Entity, flip: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().flip_x = Some(flip);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_flip_y(entity: Entity, flip: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().flip_y = Some(flip);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_visible(entity: Entity, visible: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().visible = Some(visible);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_record_sprite_renderer_order(entity: Entity, order: i16) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().order_in_layer = Some(order);
    });
}

#[cfg(feature = "dimension-2d")]
pub fn overlay_get_sprite_renderer(entity: Entity) -> Option<PendingSpriteRenderer> {
    SPRITE_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending tilemap tile write into the overlay (from
/// `acacia_tilemap_set_tile`). `None` clears the cell.
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_tilemap_tile(entity: Entity, x: u32, y: u32, tile: Option<u32>) {
    TILEMAP_TILE_OVERLAY.with(|o| {
        o.borrow_mut()
            .entry(entity)
            .or_default()
            .insert((x, y), tile);
    });
}

/// Return this script's pending tile write for `entity` at `(x, y)`, if any.
/// `Some(None)` means the script cleared the cell this dispatch.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_tilemap_tile(entity: Entity, x: u32, y: u32) -> Option<Option<u32>> {
    TILEMAP_TILE_OVERLAY.with(|o| {
        o.borrow()
            .get(&entity)
            .and_then(|m| m.get(&(x, y)))
            .copied()
    })
}

/// Record a pending whole-light write into the overlay (from `acacia_light_set`).
#[cfg(feature = "dimension-3d")]
pub fn overlay_record_light(entity: Entity, light: FfiLight) {
    LIGHT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, light);
    });
}

/// Return this script's pending 3D light write for `entity`, if any.
#[cfg(feature = "dimension-3d")]
pub fn overlay_get_light(entity: Entity) -> Option<FfiLight> {
    LIGHT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole 2D-light write into the overlay (from
/// `acacia_light2d_set`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_light2d(entity: Entity, light: FfiLight2D) {
    LIGHT_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, light);
    });
}

/// Return this script's pending 2D light write for `entity`, if any.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_light2d(entity: Entity) -> Option<FfiLight2D> {
    LIGHT_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending 2D shadow-caster polygon write into the overlay (from
/// `acacia_shadow_caster2d_set` / `acacia_shadow_caster2d_clear`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_shadow_caster2d(entity: Entity, shape: Vec<Vec2>) {
    SHADOW_CASTER_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, shape);
    });
}

/// Return this script's pending 2D shadow-caster polygon for `entity`, if any.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_shadow_caster2d(entity: Entity) -> Option<Vec<Vec2>> {
    SHADOW_CASTER_2D_OVERLAY.with(|o| o.borrow().get(&entity).cloned())
}
