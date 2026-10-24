#![forbid(unsafe_code)]

use super::*;

/// Record an arbitrary FFI value into the current script's read-through
/// overlay. The `key` must be unique for the logical value, for example
/// `"acacia.collider3d.box"`.
pub fn overlay_record_value<T: Clone + 'static>(entity: Entity, key: &'static str, value: T) {
    TYPED_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, key), Box::new(value));
    });
}

/// Record arbitrary bytes into the current script's read-through overlay.
pub fn overlay_record_bytes(entity: Entity, key: &'static str, bytes: Vec<u8>) {
    BYTE_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, key), bytes);
    });
}

/// Return an arbitrary FFI value from the current script's read-through
/// overlay, if it was recorded with exactly the type `T`.
pub fn overlay_get_value<T: Clone + 'static>(entity: Entity, key: &'static str) -> Option<T> {
    TYPED_OVERLAY.with(|o| {
        let map = o.borrow();
        map.get(&(entity, key))?.downcast_ref::<T>().cloned()
    })
}

/// Return arbitrary bytes from the current script's read-through overlay.
pub fn overlay_get_bytes(entity: Entity, key: &'static str) -> Option<Vec<u8>> {
    BYTE_OVERLAY.with(|o| o.borrow().get(&(entity, key)).cloned())
}

pub fn overlay_record_name(entity: Entity, name: String) {
    NAME_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, name);
    });
}

pub fn overlay_get_name(entity: Entity) -> Option<String> {
    NAME_OVERLAY.with(|o| o.borrow().get(&entity).cloned())
}

pub fn overlay_record_active(entity: Entity, active: bool) {
    ACTIVE_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, active);
    });
}

pub fn overlay_get_active(entity: Entity) -> Option<bool> {
    ACTIVE_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_parent(entity: Entity, parent: Option<Entity>) {
    PARENT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, parent);
    });
}

/// The outer `Option` distinguishes no pending parent write from a pending
/// "remove parent" write.
pub fn overlay_get_parent(entity: Entity) -> Option<Option<Entity>> {
    PARENT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_joint(entity: Entity, joint: FfiJoint) {
    JOINT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, Some(joint));
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_joint_removed(entity: Entity) {
    JOINT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, None);
    });
}

/// The outer `Option` distinguishes no pending joint write from a pending
/// remove.
#[cfg(feature = "dimension-3d")]
pub fn overlay_get_joint(entity: Entity) -> Option<Option<FfiJoint>> {
    JOINT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_mesh_renderer(
    entity: Entity,
    material: [u8; 16],
    sort_order: u16,
    sort_layer: u8,
    casts_shadows: u8,
    global_illumination: u8,
    lightmap_scale: f32,
) {
    MESH_RENDERER_OVERLAY.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.material = Some(material);
        entry.sort_order = Some(sort_order);
        entry.sort_layer = Some(sort_layer);
        entry.casts_shadows = Some(casts_shadows);
        entry.global_illumination = Some(global_illumination);
        entry.lightmap_scale = Some(lightmap_scale);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_mesh_renderer_color(entity: Entity, color: [f32; 4]) {
    MESH_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().color = Some(color);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_get_mesh_renderer(entity: Entity) -> Option<PendingMeshRenderer> {
    MESH_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_decal(entity: Entity, decal: PendingDecal) {
    DECAL_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, decal);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_get_decal(entity: Entity) -> Option<PendingDecal> {
    DECAL_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_billboard_renderer(entity: Entity, renderer: PendingBillboardRenderer) {
    BILLBOARD_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, renderer);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_get_billboard_renderer(entity: Entity) -> Option<PendingBillboardRenderer> {
    BILLBOARD_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_mesh_filter(entity: Entity, mesh: [u8; 16]) {
    MESH_FILTER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, mesh);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_get_mesh_filter(entity: Entity) -> Option<[u8; 16]> {
    MESH_FILTER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_record_blend_shape_weight(entity: Entity, name: &str, weight: f32) {
    BLEND_SHAPE_OVERLAY.with(|o| {
        o.borrow_mut()
            .entry(entity)
            .or_default()
            .insert(name.to_string(), weight);
    });
}

#[cfg(feature = "dimension-3d")]
pub fn overlay_get_blend_shape_weight(entity: Entity, name: &str) -> Option<f32> {
    BLEND_SHAPE_OVERLAY.with(|o| o.borrow().get(&entity).and_then(|m| m.get(name).copied()))
}

/// Record a callback-local component enable write.
pub fn overlay_record_component_enabled(
    entity: Entity,
    component_id: acacia_core::ComponentTypeId,
    enabled: bool,
) {
    super::COMPONENT_ENABLED_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, component_id), enabled);
    });
}

/// Read a pending component enable write from this callback.
pub fn overlay_get_component_enabled(
    entity: Entity,
    component_id: acacia_core::ComponentTypeId,
) -> Option<bool> {
    super::COMPONENT_ENABLED_OVERLAY.with(|o| o.borrow().get(&(entity, component_id)).copied())
}
