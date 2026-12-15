//! UI property and motion ports connecting `acacia-ui-mount` to
//! `acacia-ui-api::motion` and `acacia-tween`.

mod backend;
mod targets;

use acacia_ecs::World;
use acacia_ui_api::motion::UiPropertyPort;

pub use backend::MountUIPropertyBackend;

/// Global property backend registered on worlds driving UI motion.
pub static UI_PROPERTY_BACKEND: MountUIPropertyBackend = MountUIPropertyBackend;

/// Register [`UI_PROPERTY_BACKEND`] as the world's [`UiPropertyPort`] if absent.
pub fn ensure_property_port(world: &mut World) {
    if !world.resources().contains::<UiPropertyPort>() {
        world.insert_resource(UiPropertyPort::new(&UI_PROPERTY_BACKEND));
    }
}
