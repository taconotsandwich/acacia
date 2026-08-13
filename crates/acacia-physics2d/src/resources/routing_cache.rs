use acacia_core::Entity;
use acacia_ecs::Resource;
use hashbrown::HashMap;

use crate::components::WorldId2D;

#[derive(Default)]
pub struct PhysicsRoutingCache2D {
    pub body_world: HashMap<Entity, WorldId2D>,
}

impl Resource for PhysicsRoutingCache2D {}
