//! Transform propagation shared by the 2D and 3D hierarchies.
//!
//! Starts from changed local transforms and parent assignments. Clean roots
//! and unrelated child links are not visited. A node whose parent carries no
//! transform is a root.

use alloc::vec::Vec;

use acacia_core::{ComponentTypeId, Entity};
use hashbrown::HashSet;

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
use crate::world::World;

/// One dimension's local and world transform pair.
pub(crate) trait TransformSpace {
    type Local: Copy + Send + Sync + 'static;
    type Global: Copy + PartialEq + Send + Sync + 'static;

    /// The world transform of a node with no transformed parent.
    fn root(local: &Self::Local) -> Self::Global;
    /// A child's world transform under its parent's.
    fn combine(parent: &Self::Global, local: &Self::Local) -> Self::Global;
    /// The reader that remembers which changes were already propagated.
    fn changes(world: &World) -> ChangeReader;
    fn advance(world: &mut World, cursor: ChangeCursor);
}

#[derive(Clone, Copy)]
struct Ids {
    local: ComponentTypeId,
    global: ComponentTypeId,
    parent: ComponentTypeId,
    children: ComponentTypeId,
}

pub(crate) fn propagate<S: TransformSpace>(world: &mut World) {
    let read = world.change_read(&S::changes(world));
    let ids = Ids {
        local: ComponentTypeId::of::<S::Local>(),
        global: ComponentTypeId::of::<S::Global>(),
        parent: ComponentTypeId::of::<Parent>(),
        children: ComponentTypeId::of::<Children>(),
    };
    // An entity whose local transform and parent both changed is listed
    // twice; the `propagated` check below visits it once.
    let mut dirty: Vec<_> = world
        .iter_component_changes_by_id(ids.local, read)
        .map(|change| change.entity)
        .collect();
    dirty.extend(
        world
            .iter_component_changes_by_id(ids.parent, read)
            .map(|change| change.entity)
            .filter(|entity| {
                world
                    .get_component_by_id::<S::Local>(*entity, ids.local)
                    .is_some()
            }),
    );
    sort_entities_by_hierarchy_depth(world, &mut dirty, ids.parent);
    let mut propagated = HashSet::new();
    let mut child_stack = Vec::new();
    for entity in dirty {
        if !world.is_alive(entity) || propagated.contains(&entity) {
            continue;
        }
        let Some(local) = world
            .get_component_by_id::<S::Local>(entity, ids.local)
            .map(|value| *value)
        else {
            continue;
        };
        let parent = world
            .get_component_by_id::<Parent>(entity, ids.parent)
            .map(|parent| parent.0);
        let global = match parent {
            None => S::root(&local),
            Some(parent) => match world
                .get_component_by_id::<S::Global>(parent, ids.global)
                .map(|value| *value)
            {
                Some(parent_global) => S::combine(&parent_global, &local),
                // The parent's own transform is not propagated yet.
                None if world
                    .get_component_by_id::<S::Local>(parent, ids.local)
                    .is_some() =>
                {
                    continue;
                }
                // A parent without a transform (a general node) leaves this
                // node a transform root.
                None => S::root(&local),
            },
        };

        propagated.insert(entity);
        if write_if_changed::<S>(world, ids, entity, global) {
            propagate_children::<S>(world, ids, entity, &mut child_stack, &mut propagated);
        }
    }
    S::advance(world, read.through());
}

fn propagate_children<S: TransformSpace>(
    world: &mut World,
    ids: Ids,
    entity: Entity,
    child_stack: &mut Vec<(Entity, Entity)>,
    propagated: &mut HashSet<Entity>,
) {
    enqueue_children(world, ids.children, child_stack, entity);
    while let Some((parent, child)) = child_stack.pop() {
        if !world.is_alive(child) || !propagated.insert(child) {
            continue;
        }
        let Some(local) = world
            .get_component_by_id::<S::Local>(child, ids.local)
            .map(|value| *value)
        else {
            continue;
        };
        let Some(parent_global) = world
            .get_component_by_id::<S::Global>(parent, ids.global)
            .map(|value| *value)
        else {
            continue;
        };
        let global = S::combine(&parent_global, &local);
        if write_if_changed::<S>(world, ids, child, global) {
            enqueue_children(world, ids.children, child_stack, child);
        }
    }
}

/// Push `parent`'s children onto a depth-first stack, first child on top.
pub(crate) fn enqueue_children(
    world: &World,
    children: ComponentTypeId,
    child_stack: &mut Vec<(Entity, Entity)>,
    parent: Entity,
) {
    if let Some(list) = world.get_component_by_id::<Children>(parent, children) {
        child_stack.reserve(list.0.len());
        child_stack.extend(list.0.iter().rev().map(|child| (parent, *child)));
    }
}

fn write_if_changed<S: TransformSpace>(
    world: &mut World,
    ids: Ids,
    entity: Entity,
    global: S::Global,
) -> bool {
    let existing = world
        .get_component_by_id::<S::Global>(entity, ids.global)
        .map(|existing| *existing == global);
    match existing {
        Some(true) => false,
        Some(false) => {
            *world
                .get_component_mut_by_id::<S::Global>(entity, ids.global)
                .expect("world transform was read above") = global;
            true
        }
        None => {
            world.add_component(entity, global);
            true
        }
    }
}
