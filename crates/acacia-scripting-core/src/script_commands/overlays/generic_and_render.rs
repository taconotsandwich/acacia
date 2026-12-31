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

/// Change the overlay value in place, if one of type `T` was recorded.
pub fn overlay_change_value<T: 'static, R>(
    entity: Entity,
    key: &'static str,
    change: impl FnOnce(&mut T) -> R,
) -> Option<R> {
    TYPED_OVERLAY.with(|overlay| {
        let mut overlay = overlay.borrow_mut();
        overlay.get_mut(&(entity, key))?.downcast_mut::<T>().map(change)
    })
}

pub fn overlay_update_value<T: Default + 'static>(entity: Entity, key: &'static str, update: impl FnOnce(&mut T)) {
    TYPED_OVERLAY.with(|overlay| {
        let mut overlay = overlay.borrow_mut();
        let value = overlay.entry((entity, key)).or_insert_with(|| Box::new(T::default()));
        update(value.downcast_mut::<T>().expect("overlay key must keep its value type"));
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
    overlay_read_value(entity, key, T::clone)
}

/// Run `read` on the overlay value, if one of type `T` was recorded. `read` must
/// not write an overlay.
pub fn overlay_read_value<T: 'static, R>(entity: Entity, key: &'static str, read: impl FnOnce(&T) -> R) -> Option<R> {
    overlay_observe_value(entity, key, |value| value.map(read))
}

/// Run `observe` on the overlay value of type `T`, or on `None` when there is
/// none, for a read that falls back to the live value. `observe` must not write
/// an overlay.
pub fn overlay_observe_value<T: 'static, R>(
    entity: Entity,
    key: &'static str,
    observe: impl FnOnce(Option<&T>) -> R,
) -> R {
    TYPED_OVERLAY.with(|overlay| {
        let overlay = overlay.borrow();
        observe(overlay.get(&(entity, key)).and_then(|value| value.downcast_ref::<T>()))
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

/// Record a callback-local component enable write.
pub fn overlay_record_component_enabled(entity: Entity, component_id: acacia_core::ComponentTypeId, enabled: bool) {
    super::COMPONENT_ENABLED_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, component_id), enabled);
    });
}

/// Read a pending component enable write from this callback.
pub fn overlay_get_component_enabled(entity: Entity, component_id: acacia_core::ComponentTypeId) -> Option<bool> {
    super::COMPONENT_ENABLED_OVERLAY.with(|o| o.borrow().get(&(entity, component_id)).copied())
}
