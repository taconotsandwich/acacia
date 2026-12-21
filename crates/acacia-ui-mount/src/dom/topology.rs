//! Live ECS DOM topology mutation (`createElement`, `append`, `remove`,
//! `cloneNode`) built directly on `World` entity spawning, hierarchy parenting,
//! recursive cloning, and subtree despawn.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICommandError;
use acacia_ui_layout::DirtyFlags;

use crate::components::{
    UIElement, UILayoutState, attach_ui_runtime_components, spawn_ui_element, spawn_ui_element_into,
};
use crate::ecs_dom::{UIWorldViews, collect_pre_order, ui_parent};
use crate::packages::UIPackageRegistry;
use crate::{MountedUIInstance, UIDocumentStore};

/// Whether `tag` names a known mountable core or package-registered UI element.
pub fn is_known_element(world: &World, tag: &str) -> bool {
    if acacia_ui_core::is_known_core_element(tag) {
        return true;
    }
    world
        .get_resource::<UIPackageRegistry>()
        .is_some_and(|registry| registry.has_element(tag))
}

/// Spawn a detached UI element entity owned by `canvas`.
pub fn create_element(world: &mut World, canvas: Entity, tag: &str) -> Result<Entity, UICommandError> {
    if !is_known_element(world, tag) {
        return Err(UICommandError::TopologyMutation);
    }
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let entity = spawn_ui_element(world, UIElement::new(canvas, tag.to_ascii_lowercase()));
        state.detached_elements.push(entity);
        entity
    })
    .ok_or(UICommandError::UnknownElement)
}

/// Materialize a detached UI element onto a pre-reserved entity for `canvas`.
pub fn create_element_into(
    world: &mut World,
    canvas: Entity,
    reserved: Entity,
    tag: &str,
) -> Result<Entity, UICommandError> {
    if !is_known_element(world, tag) {
        return Err(UICommandError::TopologyMutation);
    }
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        spawn_ui_element_into(world, reserved, UIElement::new(canvas, tag.to_ascii_lowercase()));
        state.detached_elements.push(reserved);
        reserved
    })
    .ok_or(UICommandError::UnknownElement)
}

/// Append `child` as the last child of `parent` inside `canvas`.
pub fn append_element(world: &mut World, canvas: Entity, parent: Entity, child: Entity) -> Result<(), UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let parent = state.resolve(world, parent).map_err(UICommandError::from)?;
        let child = state.resolve(world, child).map_err(UICommandError::from)?;
        if world.get::<UIElement>(parent).is_none() || world.get::<UIElement>(child).is_none() {
            return Err(UICommandError::TopologyMutation);
        }
        if parent == child || child == state.root() || is_ancestor_of(world, state.root(), child, parent) {
            return Err(UICommandError::TopologyMutation);
        }
        let previous_parent = ui_parent(world, state.root(), child);
        state.detached_elements.retain(|&entity| entity != child);
        if let Some(old_parent) = previous_parent
            && old_parent != parent
        {
            state.structural_readers.children_changed(old_parent);
            state.text_changed(world, old_parent);
            if world
                .get::<UILayoutState>(old_parent)
                .is_some_and(|l| l.taffy_node.is_some())
            {
                state.queue_layout_subtree(old_parent);
            }
            state.mark_dirty_slot(
                world,
                old_parent,
                DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY,
            );
        }
        if previous_parent != Some(parent) {
            state.structural_readers.parent_changed(child);
        }
        world.set_parent(child, parent);
        state.structural_readers.children_changed(parent);
        state.text_changed(world, parent);
        initialize_attached_subtree(world, state, child);
        if world
            .get::<UILayoutState>(parent)
            .is_some_and(|l| l.taffy_node.is_some())
        {
            state.queue_layout_subtree(parent);
        }
        state.mark_dirty_slot(
            world,
            parent,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY,
        );
        Ok(())
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Remove `element` (and its descendants) from `canvas` and despawn its ECS
/// subtree.
pub fn remove_element(world: &mut World, canvas: Entity, element: Entity) -> Result<(), UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let entity = state.resolve(world, element).map_err(UICommandError::from)?;
        if entity == state.root() {
            return Err(UICommandError::TopologyMutation);
        }
        state.despawn_subtree(world, entity, &[]);
        Ok(())
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Clone `element` (shallow or deep) into a detached element owned by `canvas`.
pub fn clone_node(world: &mut World, canvas: Entity, element: Entity, deep: bool) -> Result<Entity, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let source = state.resolve(world, element).map_err(UICommandError::from)?;
        clone_resolved(world, state, source, None, deep)
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Clone `element` onto a pre-reserved `reserved` root entity for `canvas`.
pub fn clone_node_into(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    reserved: Entity,
    deep: bool,
) -> Result<Entity, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let source = state.resolve(world, element).map_err(UICommandError::from)?;
        clone_resolved(world, state, source, Some(reserved), deep)
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

fn clone_resolved(
    world: &mut World,
    state: &mut MountedUIInstance,
    source: Entity,
    reserved: Option<Entity>,
    deep: bool,
) -> Result<Entity, UICommandError> {
    let Some(el_clone) = world.get::<UIElement>(source).map(|el| el.clone()) else {
        return Err(UICommandError::TopologyMutation);
    };
    let root = if deep {
        let cloned = match reserved {
            Some(target) => world.clone_entity_recursive_into(source, target),
            None => world.clone_entity_recursive(source, None),
        }
        .ok_or(UICommandError::UnknownElement)?;
        let nodes = collect_pre_order(world, cloned);
        attach_ui_runtime_components(world, &nodes);
        cloned
    } else {
        match reserved {
            Some(target) => {
                spawn_ui_element_into(world, target, el_clone);
                target
            }
            None => spawn_ui_element(world, el_clone),
        }
    };
    state.detached_elements.push(root);
    Ok(root)
}

fn is_ancestor_of(world: &World, root: Entity, candidate_ancestor: Entity, node: Entity) -> bool {
    let mut current = ui_parent(world, root, node);
    while let Some(parent) = current {
        if parent == candidate_ancestor {
            return true;
        }
        current = ui_parent(world, root, parent);
    }
    false
}

fn initialize_attached_subtree(world: &mut World, state: &mut MountedUIInstance, root: Entity) {
    let subtree = collect_pre_order(world, root);
    for node in subtree {
        let is_select = {
            let views = UIWorldViews::new(world);
            crate::systems::controls::select::is_select(views.tree(state), node)
        };
        if is_select {
            crate::systems::controls::select::initialize_one(world, state, node);
        }
        crate::systems::controls::picker::initialize_one(world, state, node);
        state.refresh_svg_shape_path(world, node);
        state.sync_tooltip_node(world, node);
        state.sync_default_summary(world, node);
        state.mark_dirty_slot(
            world,
            node,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY,
        );
    }
}
