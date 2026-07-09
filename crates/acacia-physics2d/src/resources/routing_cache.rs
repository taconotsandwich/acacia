use acacia_core::Entity;
use acacia_ecs::Resource;
use hashbrown::HashMap;

use crate::components::World2DId;

#[derive(Default)]
pub struct Physics2DRoutingCache {
    pub body_world: HashMap<Entity, World2DId>,
}

impl Resource for Physics2DRoutingCache {}
