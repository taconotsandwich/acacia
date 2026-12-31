//! Saving again only the nodes of a running world that may have changed.
//!
//! [`NodeWatch`] looks at what a node's outline is made of: its id, name,
//! dimension, transform, place in the tree, instance source, and the keys and
//! enable bits of its components and scripts. Each of these is an ECS
//! component, an enable bit, the set of components the entity has, or the
//! entity's id, and the world records when each was written. A managed script
//! counts as its attachment component, which goes on and off its entity with
//! the script.
//!
//! A write to the fields of a component or script changes no outline, so it
//! does not bring a node back. A caller that reads the fields of a node names
//! it, and it is saved every time.

use acacia_core::ComponentTypeId;
use acacia_ecs::{ChangeCursor, ChangeRead, ChangeReader};
#[cfg(feature = "managed-scripting")]
use acacia_script_fields::native_script_fields::NativeScriptFieldReaders;

use super::places::{NodePlace, node_places};
use super::writer::*;
use crate::load::remap::bfs_index_order;

/// Follows the nodes of one world from save to save.
#[derive(Debug, Default)]
pub struct NodeWatch {
    seen: Option<SeenNodes>,
}

/// The nodes of a world that may have changed since they were last saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangedNodes {
    /// Every node that is new or whose outline may differ, in the world's
    /// order, with all its fields.
    pub nodes: Vec<NodeData>,
    /// The nodes that left the world.
    pub removed: Vec<Uuid>,
}

/// The world as it was at the last save.
#[derive(Debug)]
struct SeenNodes {
    at: ChangeCursor,
    structure: Structure,
    codecs: Codecs,
    /// In the world's order.
    places: Vec<NodePlace>,
    positions: IdMap<Entity, usize>,
}

/// Differs when an entity was spawned, despawned, given an id, or gained or
/// lost a component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Structure {
    epoch: u64,
    ids: ChangeCursor,
}

/// Differs when a component or script that a save skipped can now be saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Codecs {
    components: u64,
    #[cfg(feature = "managed-scripting")]
    native_scripts: usize,
    #[cfg(feature = "managed-scripting")]
    managed_scripts: bool,
}

impl NodeWatch {
    /// Save every node among `entities`, as [`crate::save_world_node`] does,
    /// and follow the world from here.
    pub fn save_all(&mut self, world: &World, entities: &[Entity]) -> Result<Vec<NodeData>, NodeError> {
        self.seen = None;
        let registry = world.resource::<NodeComponentRegistry>();
        let places = node_places(world, entities);
        let nodes = save_places(world, &registry, &places, RootCountPolicy::OneOrMore)?;
        self.seen = Some(SeenNodes::new(world, &registry, places));
        Ok(nodes)
    }

    /// Save the nodes that may have changed since the last save, and those
    /// `named` whether they did or not. `entities` lists what
    /// [`save_all`](Self::save_all) would take, and is asked only when the
    /// tree may have changed.
    ///
    /// `None` means that nothing is followed, or that a node cannot be saved:
    /// only `save_all` answers then, with the nodes or the error.
    pub fn save_changed(
        &mut self,
        world: &World,
        entities: impl FnOnce() -> Vec<Entity>,
        named: &[Uuid],
    ) -> Option<ChangedNodes> {
        let mut seen = self.seen.take()?;
        let registry = world.resource::<NodeComponentRegistry>();
        if seen.codecs != Codecs::of(world, &registry) || world.change_cursor() < seen.at {
            return None;
        }
        let read = world.change_read(&ChangeReader::from_cursor(seen.at));

        let mut look = Vec::new();
        let mut removed = Vec::new();
        if seen.structure != Structure::of(world) || hierarchy_changed(world, read) {
            let before = seen;
            seen = SeenNodes::new(world, &registry, node_places(world, &entities()));
            if seen.places.iter().all(|place| place.tree.parent.is_some()) {
                return None;
            }
            look.extend(
                (0..seen.places.len()).filter(|&at| before.place(seen.places[at].entity) != Some(&seen.places[at])),
            );
            removed.extend(
                before
                    .places
                    .iter()
                    .map(|place| place.tree.id)
                    .filter(|&id| seen.position_of(world, id).is_none()),
            );
        }
        look.extend(outline_changes(world, read).filter_map(|entity| seen.positions.get(&entity).copied()));
        look.extend(named.iter().filter_map(|&id| seen.position_of(world, id)));
        look.sort_unstable();
        look.dedup();

        let nodes = look
            .into_iter()
            .map(|at| save_place(world, &registry, &seen.places[at]).ok())
            .collect::<Option<Vec<_>>>()?;
        seen.at = read.through();
        self.seen = Some(seen);
        Some(ChangedNodes { nodes, removed })
    }
}

impl SeenNodes {
    fn new(world: &World, registry: &NodeComponentRegistry, places: Vec<NodePlace>) -> Self {
        let places: Vec<_> = bfs_index_order(&places, |place| place.tree)
            .into_iter()
            .map(|at| places[at])
            .collect();
        Self {
            at: world.change_cursor(),
            structure: Structure::of(world),
            codecs: Codecs::of(world, registry),
            positions: places
                .iter()
                .enumerate()
                .map(|(at, place)| (place.entity, at))
                .collect(),
            places,
        }
    }

    fn place(&self, entity: Entity) -> Option<&NodePlace> {
        self.positions.get(&entity).map(|&at| &self.places[at])
    }

    /// Where the node with `id` is, if the world has one.
    fn position_of(&self, world: &World, id: Uuid) -> Option<usize> {
        let &at = self.positions.get(&world.lookup_by_id(id)?)?;
        (self.places[at].tree.id == id).then_some(at)
    }
}

impl Structure {
    fn of(world: &World) -> Self {
        Self {
            epoch: world.structural_epoch(),
            ids: world.entity_ids_changed_at(),
        }
    }
}

impl Codecs {
    fn of(
        #[cfg_attr(not(feature = "managed-scripting"), expect(unused_variables))] world: &World,
        registry: &NodeComponentRegistry,
    ) -> Self {
        Self {
            components: registry.revision(),
            #[cfg(feature = "managed-scripting")]
            native_scripts: world
                .get_resource::<NativeScriptFieldReaders>()
                .map_or(0, |readers| readers.0.len()),
            #[cfg(feature = "managed-scripting")]
            managed_scripts: world.get_resource::<ManagedScriptFieldReaders>().is_some(),
        }
    }
}

fn hierarchy_changed(world: &World, read: ChangeRead) -> bool {
    [ComponentTypeId::of::<Parent>(), ComponentTypeId::of::<Children>()]
        .into_iter()
        .any(|component| world.iter_component_changes_by_id(component, read).next().is_some())
}

/// The entities that had a part of their outline written inside `read`,
/// besides their place in the tree and their set of components. One can come
/// more than once.
fn outline_changes(world: &World, read: ChangeRead) -> impl Iterator<Item = Entity> + '_ {
    [
        ComponentTypeId::of::<Name>(),
        ComponentTypeId::of::<NodeDimension>(),
        ComponentTypeId::of::<NodeInstance>(),
        #[cfg(feature = "dimension-2d")]
        ComponentTypeId::of::<Transform2D>(),
        #[cfg(feature = "dimension-3d")]
        ComponentTypeId::of::<Transform3D>(),
        #[cfg(feature = "managed-scripting")]
        ComponentTypeId::of::<PendingScriptFields>(),
    ]
    .into_iter()
    .flat_map(move |component| world.iter_component_changes_by_id(component, read))
    .map(|change| change.entity)
    .chain(world.iter_component_activity_changes(read).map(|change| change.entity))
    .chain(world.iter_activity_changes(read).map(|change| change.entity))
    .chain(world.iter_inactive_enable_changes(read))
}

#[cfg(test)]
#[path = "../tests/save/watch.rs"]
mod tests;
