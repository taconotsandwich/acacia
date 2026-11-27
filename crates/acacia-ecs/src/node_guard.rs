use acacia_core::Entity;

use crate::{Resource, World};

pub type NodeDimensionLookupFn = fn(&World, Entity) -> Option<u8>;
pub type DimensionEdgeRuleFn = fn(child: u8, parent: u8) -> bool;

#[derive(Clone, Copy)]
pub struct NodeGuardHooks {
    pub dimension_lookup: NodeDimensionLookupFn,
    pub edge_rule: DimensionEdgeRuleFn,
    pub pending_dimension_lookup: Option<NodeDimensionLookupFn>,
}

impl Resource for NodeGuardHooks {}

impl NodeGuardHooks {
    pub fn pending_dimension(world: &World, entity: Entity) -> Option<u8> {
        let lookup = world.get_resource::<Self>()?.pending_dimension_lookup?;
        lookup(world, entity)
    }
}
