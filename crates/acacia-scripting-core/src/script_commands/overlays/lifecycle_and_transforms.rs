/// Begin a per-script overlay scope. Callback-local overlays are discarded,
/// while successful phase-batched transform writes remain visible until the
/// packet scope ends.
pub fn begin_script_overlay() {
    let already_active = OVERLAY_SCOPE_ACTIVE.with(|active| active.replace(true));
    if !already_active {
        return;
    }
    clear_callback_overlays();
}

fn clear_callback_overlays() {
    #[cfg(feature = "dimension-3d")]
    CAMERA_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    RIGIDBODY_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    RIGIDBODY_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    CAMERA_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    SPRITE_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    TILEMAP_TILE_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    LIGHT_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    LIGHT_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    SHADOW_CASTER_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    BYTE_OVERLAY.with(|o| o.borrow_mut().clear());
    TYPED_OVERLAY.with(|o| o.borrow_mut().clear());
    NAME_OVERLAY.with(|o| o.borrow_mut().clear());
    ACTIVE_OVERLAY.with(|o| o.borrow_mut().clear());
    COMPONENT_ENABLED_OVERLAY.with(|o| o.borrow_mut().clear());
    PARENT_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    JOINT_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    MESH_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    DECAL_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    BILLBOARD_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    MESH_FILTER_OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-3d")]
    BLEND_SHAPE_OVERLAY.with(|o| o.borrow_mut().clear());
}

fn clear_transform_overlays() {
    #[cfg(feature = "dimension-3d")]
    OVERLAY.with(|o| o.borrow_mut().clear());
    #[cfg(feature = "dimension-2d")]
    OVERLAY_2D.with(|o| o.borrow_mut().clear());
}

/// End the current packet overlay scope and discard every pending overlay.
pub fn end_script_overlay() {
    let was_active = OVERLAY_SCOPE_ACTIVE.with(|active| active.replace(false));
    if was_active {
        clear_callback_overlays();
        clear_transform_overlays();
    }
}

/// Record a pending full-transform write into the overlay (from `SetTransform`).
#[cfg(feature = "dimension-3d")]
pub fn overlay_record_transform(entity: Entity, transform: FfiTransform3D) {
    OVERLAY.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.position = Some(transform.position.into());
        entry.rotation = Some(transform.rotation.into());
        entry.scale = Some(transform.scale.into());
    });
}

/// Record a pending position write into the overlay (from `SetPosition`).
#[cfg(feature = "dimension-3d")]
pub fn overlay_record_position(entity: Entity, position: Vec3) {
    OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().position = Some(position);
    });
}

/// Return this script's pending transform writes for `entity`, if any.
#[cfg(feature = "dimension-3d")]
pub fn overlay_get(entity: Entity) -> Option<PendingTransform3D> {
    OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// `true` when no pending 3D transform *or* parent writes exist this frame.
///
/// The world-space read-through walks the ancestor chain merging both the
/// transform overlay (translation/rotation/scale) and the parent overlay
/// (pending reparents change the chain shape). When both are empty the walk
/// cannot find any dirty ancestor, so the getters can skip it entirely and
/// return the live `GlobalTransform3D`. This is the cheap guard for the
/// hot, no-writes-anywhere frame.
#[cfg(feature = "dimension-3d")]
pub fn transform_or_parent_overlay_is_empty() -> bool {
    OVERLAY.with(|o| o.borrow().is_empty()) && PARENT_OVERLAY.with(|o| o.borrow().is_empty())
}

/// Record a pending full 2D-transform write into the overlay (from `SetTransform2D`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_transform_2d(entity: Entity, transform: FfiTransform2D) {
    OVERLAY_2D.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.position = Some(Vec2::new(transform.position.x, transform.position.y));
        entry.rotation = Some(transform.rotation);
        entry.scale = Some(Vec2::new(transform.scale.x, transform.scale.y));
    });
}

/// Record a pending 2D position write into the overlay (from `SetPosition2D`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_position_2d(entity: Entity, position: Vec2) {
    OVERLAY_2D.with(|o| {
        o.borrow_mut().entry(entity).or_default().position = Some(position);
    });
}

/// Record a pending 2D rotation write into the overlay (from `SetRotation2D`).
#[cfg(feature = "dimension-2d")]
pub fn overlay_record_rotation_2d(entity: Entity, rotation: f32) {
    OVERLAY_2D.with(|o| {
        o.borrow_mut().entry(entity).or_default().rotation = Some(rotation);
    });
}

/// Return this script's pending 2D transform writes for `entity`, if any.
#[cfg(feature = "dimension-2d")]
pub fn overlay_get_2d(entity: Entity) -> Option<PendingTransform2D> {
    OVERLAY_2D.with(|o| o.borrow().get(&entity).copied())
}

/// `true` when no pending 2D transform *or* parent writes exist this frame.
///
/// The 2D analog of [`transform_or_parent_overlay_is_empty`]. The 2D
/// world-space read-through walks the ancestor chain merging both the 2D
/// transform overlay (translation/rotation/scale) and the parent overlay
/// (pending reparents change the chain shape; 2D hierarchy uses the same
/// `Parent`/`Children` components as 3D). When both are empty the walk cannot
/// find any dirty ancestor, so the getters can skip it and return the live
/// `GlobalTransform2D`. This is the cheap guard for the hot, no-2D-writes frame.
///
/// A pending *3D* transform overlay cannot affect a 2D descendant's
/// `GlobalTransform2D` — 2D propagation only composes `LocalTransform2D` chains
/// through `GlobalTransform2D` and never reads `GlobalTransform3D`, and an
/// entity's archetype is either 2D or 3D, never both — so this guard
/// deliberately ignores the 3D transform overlay.
#[cfg(feature = "dimension-2d")]
pub fn transform_2d_or_parent_overlay_is_empty() -> bool {
    OVERLAY_2D.with(|o| o.borrow().is_empty()) && PARENT_OVERLAY.with(|o| o.borrow().is_empty())
}
