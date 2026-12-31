pub(super) mod lifecycle_and_transforms;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

type GenericOverlayKey = (Entity, &'static str);
type TypedOverlay = HashMap<GenericOverlayKey, Box<dyn Any>>;

/// Per-entity pending transform writes for the currently-dispatching script.
///
/// Each field is `Some` only when this script wrote that field during the
/// current deferred dispatch scope. Mirrors the transform `CoreCommand`
/// value-write variants (`SetPosition`, `SetTransform`) so getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
#[cfg(feature = "dimension-3d")]
pub struct PendingTransform3D {
    pub position: Option<Vec3>,
    pub rotation: Option<Quat>,
    pub scale: Option<Vec3>,
}

/// Per-entity pending 2D transform writes for the currently-dispatching script.
///
/// Mirrors [`PendingTransform3D`] for `Transform2D` (2D rotation is a scalar
/// in radians). Each field is `Some` only when this script wrote it during the
/// current deferred dispatch scope, so the 2D getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
#[cfg(feature = "dimension-2d")]
pub struct PendingTransform2D {
    pub position: Option<Vec2>,
    pub rotation: Option<f32>,
    pub scale: Option<Vec2>,
}

thread_local! {
    static OVERLAY_SCOPE_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static BYTE_OVERLAY: RefCell<HashMap<GenericOverlayKey, Vec<u8>>> =
        RefCell::new(HashMap::new());
    static TYPED_OVERLAY: RefCell<TypedOverlay> = RefCell::new(HashMap::new());
    static NAME_OVERLAY: RefCell<HashMap<Entity, String>> = RefCell::new(HashMap::new());
    static COMPONENT_ENABLED_OVERLAY: RefCell<HashMap<(Entity, acacia_core::ComponentTypeId), bool>> = RefCell::new(HashMap::new());
    static ACTIVE_OVERLAY: RefCell<HashMap<Entity, bool>> = RefCell::new(HashMap::new());
    static PARENT_OVERLAY: RefCell<HashMap<Entity, Option<Entity>>> = RefCell::new(HashMap::new());
}

#[cfg(feature = "dimension-2d")]
thread_local! {
    static OVERLAY_2D: RefCell<HashMap<Entity, PendingTransform2D>> =
        RefCell::new(HashMap::new());
}

#[cfg(feature = "dimension-3d")]
thread_local! {
    static OVERLAY: RefCell<HashMap<Entity, PendingTransform3D>> = RefCell::new(HashMap::new());
}

mod generic_and_render;
pub use generic_and_render::{
    overlay_change_value, overlay_get_active, overlay_get_bytes, overlay_get_component_enabled, overlay_get_name,
    overlay_get_parent, overlay_get_value, overlay_read_value, overlay_record_active, overlay_record_bytes,
    overlay_record_component_enabled, overlay_record_name, overlay_record_parent, overlay_record_value,
    overlay_update_value,
};
