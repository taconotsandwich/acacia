//! Transition and animation events: who hears them before they reach dispatch.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIEventId, UIEventPhase};

use crate::MountedUIInstance;

pub fn heard(
    world: &World,
    instance: &MountedUIInstance,
    node: Entity,
    event_id: UIEventId,
    phase: UIEventPhase,
) -> bool {
    instance.has_code_listener_on_node(world, node, event_id.at(phase), false)
}
