//! Which entities a save holds, and where in the tree each of them is.

use acacia_core::ArchetypeId;

use super::writer::{Children, Entity, IdMap, Parent, World};
use crate::load::remap::TreePlace;

/// One entity a save holds as a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NodePlace {
    pub(super) entity: Entity,
    pub(super) tree: TreePlace,
    /// Names the set of components the entity has.
    pub(super) archetype: ArchetypeId,
}

/// The places of `entities`, in their order. Entities without an id, and
/// generated subtrees (see [`World::is_left_out_of_copies`]), are left out. A
/// node whose parent is left out is a root.
pub(super) fn node_places(world: &World, entities: &[Entity]) -> Vec<NodePlace> {
    let mut generated = GeneratedSubtrees::default();
    let mut places = Vec::with_capacity(entities.len());
    let mut ids = IdMap::default();
    for &entity in entities {
        let (Some(archetype), Some(id)) = (world.archetype_of(entity), world.get_entity_id(entity)) else {
            continue;
        };
        if generated.holds(world, entity) {
            continue;
        }
        ids.insert(entity, id);
        places.push(NodePlace {
            entity,
            tree: TreePlace {
                id,
                parent: None,
                order: 0,
            },
            archetype,
        });
    }

    let mut siblings = SiblingOrders::default();
    for place in &mut places {
        if let Some(parent) = world.get_component::<Parent>(place.entity).map(|parent| parent.0) {
            place.tree.parent = ids.get(&parent).copied();
            place.tree.order = siblings.order(world, parent, place.entity);
        }
    }
    places
}

/// The subtrees systems make from their parent's data: the entities a clone
/// leaves out and everything under them. The system makes the subtree again
/// after a load, so a save holds none of it.
#[derive(Default)]
struct GeneratedSubtrees {
    /// Whether an entity visited before is in one.
    entities: IdMap<Entity, bool>,
    /// Whether an archetype met before is one a clone leaves out.
    archetypes: IdMap<ArchetypeId, bool>,
}

impl GeneratedSubtrees {
    fn holds(&mut self, world: &World, entity: Entity) -> bool {
        let mut path = Vec::new();
        let mut current = Some(entity);
        let mut generated = false;
        while let Some(entity) = current {
            if let Some(&known) = self.entities.get(&entity) {
                generated = known;
                break;
            }
            path.push(entity);
            generated = world.archetype_of(entity).is_some_and(|archetype| {
                *self
                    .archetypes
                    .entry(archetype)
                    .or_insert_with(|| world.is_left_out_of_copies(entity))
            });
            if generated {
                break;
            }
            current = world.get_component::<Parent>(entity).map(|parent| parent.0);
        }
        self.entities.extend(path.into_iter().map(|entity| (entity, generated)));
        generated
    }
}

/// The order of nodes among their siblings, from the position in the parent's
/// `Children` list.
#[derive(Default)]
struct SiblingOrders {
    orders: IdMap<(Entity, Entity), i32>,
    read: IdMap<Entity, ()>,
}

impl SiblingOrders {
    fn order(&mut self, world: &World, parent: Entity, child: Entity) -> i32 {
        if self.read.insert(parent, ()).is_none()
            && let Some(children) = world.get_component::<Children>(parent)
        {
            for (position, &child) in children.0.iter().enumerate() {
                self.orders.entry((parent, child)).or_insert(position as i32 * 10);
            }
        }
        self.orders.get(&(parent, child)).copied().unwrap_or(0)
    }
}
