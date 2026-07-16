use std::collections::HashSet;
use std::fmt;

use acacia_core::Entity;
use acacia_derive::Component;
use glam::{Quat, Vec3};
use smallvec::SmallVec;

use crate::command::Bundle;
use crate::disable::{Disabled, DisabledByParent};
use crate::transform2d::LocalTransform2D;
use crate::transform3d::LocalTransform3D;
use crate::world::World;

struct RecursiveCloneScopeGuard {
    world: *mut World,
}

impl RecursiveCloneScopeGuard {
    fn new(world: &mut World) -> Self {
        world.begin_recursive_clone_scope();
        Self { world }
    }
}

impl Drop for RecursiveCloneScopeGuard {
    fn drop(&mut self) {
        unsafe {
            (*self.world).end_recursive_clone_scope();
        }
    }
}

/// Marks an entity as a child of another entity.
#[derive(Component)]
pub struct Parent(pub Entity);

/// Stores the list of children for an entity. Inline-optimized for up to 8 children.
#[derive(Component)]
pub struct Children(pub SmallVec<[Entity; 8]>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetParentError {
    ChildNotAlive,
    ParentNotAlive,
    SelfParent,
    Cycle,
}

impl fmt::Display for SetParentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ChildNotAlive => "child entity is not alive",
            Self::ParentNotAlive => "parent entity is not alive",
            Self::SelfParent => "an entity cannot be its own parent",
            Self::Cycle => "parent assignment would create a hierarchy cycle",
        })
    }
}

impl std::error::Error for SetParentError {}

impl World {
    /// Validate a parent assignment without mutating the hierarchy.
    pub fn validate_parent_assignment(
        &self,
        child: Entity,
        parent: Entity,
    ) -> Result<(), SetParentError> {
        if !self.is_alive(child) || self.is_despawning(child) {
            return Err(SetParentError::ChildNotAlive);
        }
        if !self.is_alive(parent) || self.is_despawning(parent) {
            return Err(SetParentError::ParentNotAlive);
        }
        if child == parent {
            return Err(SetParentError::SelfParent);
        }

        let mut ancestor = parent;
        let mut visited = HashSet::new();
        loop {
            if ancestor == child || !visited.insert(ancestor) {
                return Err(SetParentError::Cycle);
            }
            let Some(next) = self.get_component::<Parent>(ancestor).map(|value| value.0) else {
                return Ok(());
            };
            ancestor = next;
        }
    }

    /// Set `parent` as the parent of `child`.
    ///
    /// If `child` already has a parent, it is removed from that parent's
    /// `Children` list first. The old parent's `Children` component is dropped
    /// entirely if the list becomes empty.
    ///
    /// # Panics
    ///
    /// Panics if either entity is not alive, if `child == parent`, or if the
    /// assignment would create a hierarchy cycle.
    pub fn set_parent(&mut self, child: Entity, parent: Entity) {
        if let Err(error) = self.validate_parent_assignment(child, parent) {
            panic!("{error}");
        }

        // Detach from old parent, if any.
        let old_parent = self.get_component::<Parent>(child).map(|p| p.0);
        if let Some(old) = old_parent {
            if let Some(children) = self.get_component_mut::<Children>(old) {
                children.0.retain(|e| *e != child);
                let empty = children.0.is_empty();
                if empty {
                    self.remove_component::<Children>(old);
                }
            }
        }

        let parent_disabled =
            self.get::<Disabled>(parent).is_some() || self.is_disabled_by_parent(parent);

        // Parent and inherited activity enter storage together. First-time
        // parenting is one transition; reparenting overwrites both values in
        // place without moving the child at all.
        (Parent(parent), DisabledByParent(parent_disabled)).apply(child, self);

        if let Some(children) = self.get_component_mut::<Children>(parent) {
            if !children.0.contains(&child) {
                children.0.push(child);
            }
        } else {
            self.add_component(parent, Children(smallvec::smallvec![child]));
        }
        self.mark_hierarchy_transform_dirty(child);

        // Reconcile disabled state with new parent.
        if parent_disabled {
            self.propagate_disabled(child);
        } else if self.get::<Disabled>(child).is_none() {
            self.propagate_enabled(child);
        }
    }

    /// Remove the parent-child relationship for `child`.
    ///
    /// No-op if `child` is not alive or has no parent.
    pub fn remove_parent(&mut self, child: Entity) {
        if !self.is_alive(child) {
            return;
        }

        let parent = match self.get_component::<Parent>(child).map(|p| p.0) {
            Some(p) => p,
            None => return,
        };

        if let Some(children) = self.get_component_mut::<Children>(parent) {
            children.0.retain(|e| *e != child);
            let empty = children.0.is_empty();
            if empty {
                self.remove_component::<Children>(parent);
            }
        }

        let removed = self
            .force_remove_component_by_id(child, acacia_core::ComponentTypeId::of::<Parent>())
            .unwrap_or(false);
        if !removed || !self.is_alive(child) || self.get_component::<Parent>(child).is_some() {
            return;
        }
        self.mark_hierarchy_transform_dirty(child);

        // A detached node has no disabled ancestor. Keep the derived component
        // in place and mutate its value so future hierarchy toggles are
        // nonstructural.
        self.set_disabled_by_parent(child, false);
        if self.get::<Disabled>(child).is_none() {
            self.propagate_enabled(child);
        }
    }

    /// Remove every live hierarchy edge that points to or from an entity that
    /// is about to be despawned. The dying entity keeps its own Parent and
    /// Children components until normal removal so component hooks still fire
    /// exactly once through the despawn path.
    pub(crate) fn cleanup_hierarchy_references_for_despawn(&mut self, entity: Entity) {
        if let Some(parent) = self.get_component::<Parent>(entity).map(|value| value.0) {
            if self.is_alive(parent) {
                let empty = if let Some(children) = self.get_component_mut::<Children>(parent) {
                    children.0.retain(|child| *child != entity);
                    children.0.is_empty()
                } else {
                    false
                };
                if empty {
                    self.remove_component::<Children>(parent);
                }
            }
        }

        let children = self
            .get_component::<Children>(entity)
            .map(|children| children.0.clone())
            .unwrap_or_default();
        for child in children {
            if !self.is_alive(child)
                || self.get_component::<Parent>(child).map(|parent| parent.0) != Some(entity)
            {
                continue;
            }
            let removed = self
                .force_remove_component_by_id(child, acacia_core::ComponentTypeId::of::<Parent>())
                .unwrap_or(false);
            if !removed || !self.is_alive(child) || self.get_component::<Parent>(child).is_some() {
                continue;
            }
            self.mark_hierarchy_transform_dirty(child);
            self.set_disabled_by_parent(child, false);
            if self.get::<Disabled>(child).is_none() {
                self.propagate_enabled(child);
            }
        }
    }

    fn mark_hierarchy_transform_dirty(&mut self, entity: Entity) {
        if self.get_component::<LocalTransform2D>(entity).is_some() {
            let _ = self.get_component_mut::<LocalTransform2D>(entity);
        }
        if self.get_component::<LocalTransform3D>(entity).is_some() {
            let _ = self.get_component_mut::<LocalTransform3D>(entity);
        }
    }

    /// Deep-clone an entity and its entire subtree. Returns the root of the
    /// cloned subtree, or `None` if `source` is dead.
    ///
    /// - `parent`: if `Some`, the clone is attached as a child.
    /// - `transform_override`: if `Some`, overrides the clone's position and rotation.
    ///
    /// Component data is cloned via `clone_fn` when available, or raw memcpy
    /// otherwise. The `Parent` and `Children` components are NOT copied from the
    /// source — they are rebuilt to reflect the cloned hierarchy.
    pub fn clone_entity_recursive(
        &mut self,
        source: Entity,
        parent: Option<Entity>,
        transform_override: Option<(Vec3, Quat)>,
    ) -> Option<Entity> {
        if !self.is_alive(source) {
            return None;
        }

        let _scope = RecursiveCloneScopeGuard::new(self);
        let cloned_root = self.clone_single_entity(source);

        // Apply transform override on the root clone.
        if let Some((pos, rot)) = transform_override {
            if let Some(lt) = self.get_component_mut::<LocalTransform3D>(cloned_root) {
                lt.position = pos;
                lt.rotation = rot;
            }
        }

        // Set parent on root clone.
        if let Some(p) = parent {
            if self.is_alive(p) {
                self.set_parent(cloned_root, p);
            }
        }

        let mut visited = HashSet::from([source]);
        let mut stack: Vec<(Entity, Entity)> = self
            .get_component::<Children>(source)
            .map(|children| {
                children
                    .0
                    .iter()
                    .rev()
                    .copied()
                    .map(|child| (child, cloned_root))
                    .collect()
            })
            .unwrap_or_default();
        while let Some((source_child, cloned_parent)) = stack.pop() {
            if !self.is_alive(source_child) || !visited.insert(source_child) {
                continue;
            }

            let cloned_child = self.clone_single_entity(source_child);
            self.set_parent(cloned_child, cloned_parent);
            if let Some(children) = self.get_component::<Children>(source_child) {
                stack.extend(
                    children
                        .0
                        .iter()
                        .rev()
                        .copied()
                        .map(|child| (child, cloned_child)),
                );
            }
        }

        Some(cloned_root)
    }

    /// Deep-clone `source`'s subtree onto a caller-supplied `root` entity,
    /// instead of allocating a fresh root the way [`Self::clone_entity_recursive`]
    /// does. Returns `Some(root)` on success, or `None` if `source` or `root` is
    /// dead.
    ///
    /// `root` may be a **reserved-but-unflushed** entity (from
    /// [`World::reserve_entity`]): it is materialized here, then the prototype's
    /// components are cloned onto it. This is the primitive deferred `instantiate`
    /// needs — it hands the caller a stable, alive entity id immediately and, at
    /// flush, produces the deep clone (heap-owning fields deep-copied via each
    /// column's `clone_fn`) rooted at that exact id. The clone fires the same
    /// clone observers and records the same recursive-clone scope as
    /// `clone_entity_recursive`; only the root allocation differs.
    ///
    /// The root's `Parent`/`Children` edges are not copied from `source`
    /// (hierarchy is rebuilt); attach the clone under a parent with a separate
    /// `set_parent`. Descendants are cloned as fresh entities.
    pub fn clone_entity_recursive_into(
        &mut self,
        source: Entity,
        root: Entity,
        transform_override: Option<(Vec3, Quat)>,
    ) -> Option<Entity> {
        if !self.is_alive(source) || !self.is_alive(root) {
            return None;
        }

        let _scope = RecursiveCloneScopeGuard::new(self);

        // Materialize a reserved root into the empty archetype before copying
        // components onto it; a no-op for an already-materialized entity.
        self.flush_reserved_entity(root);
        self.clone_components_onto(source, root);

        // Apply transform override on the root clone.
        if let Some((pos, rot)) = transform_override {
            if let Some(lt) = self.get_component_mut::<LocalTransform3D>(root) {
                lt.position = pos;
                lt.rotation = rot;
            }
        }

        let mut visited = HashSet::from([source]);
        let mut stack: Vec<(Entity, Entity)> = self
            .get_component::<Children>(source)
            .map(|children| {
                children
                    .0
                    .iter()
                    .rev()
                    .copied()
                    .map(|child| (child, root))
                    .collect()
            })
            .unwrap_or_default();
        while let Some((source_child, cloned_parent)) = stack.pop() {
            if !self.is_alive(source_child) || !visited.insert(source_child) {
                continue;
            }

            let cloned_child = self.clone_single_entity(source_child);
            self.set_parent(cloned_child, cloned_parent);
            if let Some(children) = self.get_component::<Children>(source_child) {
                stack.extend(
                    children
                        .0
                        .iter()
                        .rev()
                        .copied()
                        .map(|child| (child, cloned_child)),
                );
            }
        }

        Some(root)
    }

    /// Despawn `entity` and all of its descendants recursively.
    ///
    /// The entity is first detached from its own parent (if any). Then every
    /// entity in the subtree is despawned via depth-first traversal.
    ///
    /// No-op if `entity` is not alive.
    pub fn despawn_recursive(&mut self, entity: Entity) {
        if !self.is_alive(entity) {
            return;
        }

        // Detach from any parent before destroying the subtree.
        self.remove_parent(entity);

        self.despawn_subtree(entity);
    }

    /// Collect all descendants of `root` in depth-first order.
    ///
    /// The returned list does NOT include `root` itself. Returns an empty
    /// `Vec` if `root` is dead or has no children.
    pub fn collect_descendants(&self, root: Entity) -> Vec<Entity> {
        let mut result = Vec::new();
        if !self.is_alive(root) {
            return result;
        }

        let mut visited = HashSet::from([root]);
        let mut stack: Vec<Entity> = self
            .get_component::<Children>(root)
            .map(|children| children.0.iter().rev().copied().collect())
            .unwrap_or_default();
        while let Some(entity) = stack.pop() {
            if !self.is_alive(entity) || !visited.insert(entity) {
                continue;
            }
            result.push(entity);
            if let Some(children) = self.get_component::<Children>(entity) {
                stack.extend(children.0.iter().rev().copied());
            }
        }

        result
    }

    /// Recursively despawn `entity` and all descendants without touching
    /// parent relationships (used internally by `despawn_recursive`).
    fn despawn_subtree(&mut self, entity: Entity) {
        let mut visited = HashSet::new();
        let mut stack = vec![(entity, false)];
        let mut postorder = Vec::new();

        while let Some((current, expanded)) = stack.pop() {
            if expanded {
                postorder.push(current);
                continue;
            }
            if !self.is_alive(current) || !visited.insert(current) {
                continue;
            }

            stack.push((current, true));
            if let Some(children) = self.get_component::<Children>(current) {
                stack.extend(children.0.iter().rev().copied().map(|child| (child, false)));
            }
        }

        for current in postorder {
            self.despawn(current);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::disable::{Disabled, DisabledByParent};
    use crate::world::ComponentHook;
    use acacia_core::{ComponentTypeId, RemovalPolicy};

    #[derive(Debug, Clone, Copy)]
    struct RequiresParent;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn build_chain(world: &mut World, len: usize) -> Vec<Entity> {
        let entities: Vec<Entity> = (0..len).map(|_| world.spawn()).collect();
        for pair in entities.windows(2) {
            let parent = pair[0];
            let child = pair[1];
            world.add_component(child, Parent(parent));
            world.add_component(parent, Children(smallvec::smallvec![child]));
        }
        entities
    }

    #[test]
    fn set_parent_adds_both_sides() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent);

        let child_parent = world.get_component::<Parent>(child).unwrap().0;
        assert_eq!(child_parent, parent);

        let parent_children = &world.get_component::<Children>(parent).unwrap().0;
        assert!(parent_children.contains(&child));
    }

    #[test]
    fn set_parent_reparent_updates_old() {
        let mut world = setup_world();
        let parent_a = world.spawn();
        let parent_b = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent_a);
        let child_archetype = world.entity_meta(child).archetype_id;
        world.set_parent(child, parent_b);

        let a_children = world
            .get_component::<Children>(parent_a)
            .map(|c| c.0.clone());
        let b_children = &world.get_component::<Children>(parent_b).unwrap().0;

        assert!(
            a_children.is_none_or(|kids| !kids.contains(&child)),
            "old parent should not contain child"
        );
        assert!(
            b_children.contains(&child),
            "new parent should contain child"
        );

        let child_parent = world.get_component::<Parent>(child).unwrap().0;
        assert_eq!(child_parent, parent_b);
        assert_eq!(world.entity_meta(child).archetype_id, child_archetype);
    }

    #[test]
    fn set_parent_removes_empty_children() {
        let mut world = setup_world();
        let parent_a = world.spawn();
        let parent_b = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent_a);
        world.set_parent(child, parent_b);

        // parent_a had only this one child; it should have no Children component now.
        assert!(
            world.get_component::<Children>(parent_a).is_none(),
            "old parent with no remaining children should have Children component removed"
        );
    }

    #[test]
    fn validate_parent_assignment_reports_invalid_entities_and_self_parenting() {
        let mut world = setup_world();
        let child = world.spawn();
        let parent = world.spawn();
        let dead_child = world.spawn();
        let dead_parent = world.spawn();
        world.despawn(dead_child);
        world.despawn(dead_parent);

        assert_eq!(
            world.validate_parent_assignment(dead_child, parent),
            Err(SetParentError::ChildNotAlive)
        );
        assert_eq!(
            world.validate_parent_assignment(child, dead_parent),
            Err(SetParentError::ParentNotAlive)
        );
        assert_eq!(
            world.validate_parent_assignment(child, child),
            Err(SetParentError::SelfParent)
        );
    }

    #[test]
    fn set_parent_rejects_ancestor_cycle_before_mutation() {
        let mut world = setup_world();
        let root = world.spawn();
        let middle = world.spawn();
        let leaf = world.spawn();
        world.set_parent(middle, root);
        world.set_parent(leaf, middle);

        assert_eq!(
            world.validate_parent_assignment(root, leaf),
            Err(SetParentError::Cycle)
        );
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.set_parent(root, leaf);
        }));
        assert!(panic.is_err());

        assert!(world.get_component::<Parent>(root).is_none());
        assert_eq!(world.get_component::<Parent>(middle).unwrap().0, root);
        assert_eq!(world.get_component::<Parent>(leaf).unwrap().0, middle);
        assert_eq!(
            world.get_component::<Children>(root).unwrap().0.as_slice(),
            &[middle]
        );
        assert_eq!(
            world
                .get_component::<Children>(middle)
                .unwrap()
                .0
                .as_slice(),
            &[leaf]
        );
        assert!(world.get_component::<Children>(leaf).is_none());
    }

    #[test]
    fn remove_parent_clears_both() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent);
        world.remove_parent(child);

        assert!(
            world.get_component::<Parent>(child).is_none(),
            "child should have no Parent after remove_parent"
        );
        assert!(
            world.get_component::<Children>(parent).is_none(),
            "parent should have no Children after the only child is removed"
        );
    }

    #[test]
    fn remove_parent_noop_no_parent() {
        let mut world = setup_world();
        let entity = world.spawn();

        // Must not panic.
        world.remove_parent(entity);

        assert!(world.is_alive(entity));
        assert!(world.get_component::<Parent>(entity).is_none());
    }

    #[test]
    fn direct_child_despawn_removes_parent_back_reference() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, parent);

        assert!(world.despawn(child));

        assert!(world.is_alive(parent));
        assert!(world.get_component::<Children>(parent).is_none());
    }

    #[test]
    fn direct_parent_despawn_detaches_live_children() {
        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        let parent = world.spawn();
        let child = world.spawn();
        let grandchild = world.spawn();
        world.set_parent(child, parent);
        world.set_parent(grandchild, child);
        world.set_active(parent, false);

        assert!(world.despawn(parent));

        assert!(world.is_alive(child));
        assert!(world.is_alive(grandchild));
        assert!(world.get_component::<Parent>(child).is_none());
        assert!(world.is_active_in_hierarchy(child));
        assert!(world.is_active_in_hierarchy(grandchild));
    }

    #[test]
    fn direct_parent_despawn_forces_required_parent_dependents_to_detach() {
        let mut world = setup_world();
        world.register_component::<RequiresParent>("RequiresParent");
        world
            .component_registry_mut()
            .get_mut(ComponentTypeId::of::<RequiresParent>())
            .expect("registered dependent")
            .add_required_by_id(
                ComponentTypeId::of::<Parent>(),
                "Parent",
                None,
                RemovalPolicy::Prevent,
            );
        world.component_registry_mut().rebuild_required_by();

        let parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, parent);
        world.add_component(child, RequiresParent);

        assert!(world.despawn(parent));

        assert!(world.is_alive(child));
        assert!(world.get_component::<Parent>(child).is_none());
        assert!(world.get_component::<RequiresParent>(child).is_none());
    }

    #[test]
    fn direct_parent_despawn_respects_reentrant_child_reparenting() {
        let mut world = setup_world();
        world.register_component::<RequiresParent>("RequiresParent");
        world
            .component_registry_mut()
            .get_mut(ComponentTypeId::of::<RequiresParent>())
            .expect("registered dependent")
            .add_required_by_id(
                ComponentTypeId::of::<Parent>(),
                "Parent",
                None,
                RemovalPolicy::Prevent,
            );
        world.component_registry_mut().rebuild_required_by();
        let dying_parent = world.spawn();
        let replacement_parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, dying_parent);
        world.add_component(child, RequiresParent);

        world.on_remove(
            ComponentTypeId::of::<Parent>(),
            ComponentHook {
                label: "reparent_during_parent_removal",
                callback: Arc::new(move |world, entity| {
                    if entity == child && world.is_alive(replacement_parent) {
                        world.set_parent(entity, replacement_parent);
                    }
                }),
            },
        );

        assert!(world.despawn(dying_parent));

        assert_eq!(
            world.get_component::<Parent>(child).map(|parent| parent.0),
            Some(replacement_parent)
        );
        assert_eq!(
            world
                .get_component::<Children>(replacement_parent)
                .expect("replacement parent tracks child")
                .0
                .as_slice(),
            &[child]
        );
        assert!(world.get_component::<RequiresParent>(child).is_some());
    }

    #[test]
    fn cloning_inherited_disabled_child_as_root_resets_derived_state() {
        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, parent);
        world.set_active(parent, false);
        assert!(!world.is_active_in_hierarchy(child));

        let cloned = world
            .clone_entity_recursive(child, None, None)
            .expect("live child clones");

        assert!(world.get_component::<Parent>(cloned).is_none());
        assert!(world.get_component::<DisabledByParent>(cloned).is_none());
        assert!(world.is_active_in_hierarchy(cloned));
    }

    #[test]
    fn despawn_recursive_subtree() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child_a = world.spawn();
        let child_b = world.spawn();
        let child_c = world.spawn();

        world.set_parent(child_a, parent);
        world.set_parent(child_b, parent);
        world.set_parent(child_c, parent);

        world.despawn_recursive(parent);

        assert!(!world.is_alive(parent));
        assert!(!world.is_alive(child_a));
        assert!(!world.is_alive(child_b));
        assert!(!world.is_alive(child_c));
    }

    #[test]
    fn despawn_recursive_deep() {
        let mut world = setup_world();
        let grandparent = world.spawn();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(parent, grandparent);
        world.set_parent(child, parent);

        world.despawn_recursive(grandparent);

        assert!(!world.is_alive(grandparent));
        assert!(!world.is_alive(parent));
        assert!(!world.is_alive(child));
    }

    #[test]
    fn despawn_recursive_updates_grandparent() {
        let mut world = setup_world();
        let grandparent = world.spawn();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(parent, grandparent);
        world.set_parent(child, parent);

        world.despawn_recursive(parent);

        assert!(
            world.is_alive(grandparent),
            "grandparent should still be alive"
        );
        assert!(!world.is_alive(parent), "parent should be dead");
        assert!(!world.is_alive(child), "child should be dead");

        // grandparent's Children should be empty or the component should be removed.
        let grandparent_children = world
            .get_component::<Children>(grandparent)
            .map(|c| c.0.clone());
        assert!(
            grandparent_children.is_none_or(|kids| kids.is_empty()),
            "grandparent should have no remaining children"
        );
    }

    #[test]
    fn despawn_recursive_dead_entity_noop() {
        let mut world = setup_world();
        let entity = world.spawn();

        world.despawn(entity);
        assert!(!world.is_alive(entity));

        // Must not panic.
        world.despawn_recursive(entity);
    }

    #[test]
    fn children_beyond_inline_capacity() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        struct Tag;

        let mut world = setup_world();
        world.register_component::<Tag>("Tag");

        let parent = world.spawn();
        let mut expected_children: Vec<Entity> = Vec::new();

        for _ in 0..10 {
            let child = world.spawn();
            world.set_parent(child, parent);
            expected_children.push(child);
        }

        // Force an archetype move on the parent by adding a new component.
        world.add_component(parent, Tag);

        // Children should all still be present after the archetype move.
        let kids = world.get_component::<Children>(parent).unwrap().0.clone();
        assert_eq!(
            kids.len(),
            10,
            "should have 10 children after archetype move"
        );
        for expected in &expected_children {
            assert!(
                kids.contains(expected),
                "missing child after archetype move: {expected:?}"
            );
        }
    }

    #[test]
    fn despawn_recursive_fires_on_remove_hooks_for_all() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        use crate::world::ComponentHook;
        use acacia_core::ComponentTypeId;

        #[derive(Debug, Clone, Copy, PartialEq)]
        struct Marker(u32);

        let mut world = setup_world();
        world.register_component::<Marker>("Marker");

        let marker_tid = ComponentTypeId::of::<Marker>();
        let counter = Arc::new(AtomicU32::new(0));

        let cc = counter.clone();
        world.on_remove(
            marker_tid,
            ComponentHook {
                label: "count_recursive",
                callback: Arc::new(move |_w, _e| {
                    cc.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let grandparent = world.spawn();
        let parent_a = world.spawn();
        let child_a1 = world.spawn();
        let child_a2 = world.spawn();

        world.add_component(grandparent, Marker(0));
        world.add_component(parent_a, Marker(1));
        world.add_component(child_a1, Marker(2));
        world.add_component(child_a2, Marker(3));

        world.set_parent(parent_a, grandparent);
        world.set_parent(child_a1, parent_a);
        world.set_parent(child_a2, parent_a);

        world.despawn_recursive(grandparent);

        assert_eq!(
            counter.load(Ordering::SeqCst),
            4,
            "on_remove hook should fire for all 4 entities in the subtree"
        );
    }

    #[test]
    fn collect_descendants_empty() {
        let mut world = setup_world();
        let entity = world.spawn();
        let desc = world.collect_descendants(entity);
        assert!(desc.is_empty());
    }

    #[test]
    fn collect_descendants_flat() {
        let mut world = setup_world();
        let parent = world.spawn();
        let c1 = world.spawn();
        let c2 = world.spawn();
        world.set_parent(c1, parent);
        world.set_parent(c2, parent);

        let desc = world.collect_descendants(parent);
        assert_eq!(desc.len(), 2);
        assert!(desc.contains(&c1));
        assert!(desc.contains(&c2));
    }

    #[test]
    fn collect_descendants_deep() {
        let mut world = setup_world();
        let root = world.spawn();
        let mid = world.spawn();
        let leaf = world.spawn();
        world.set_parent(mid, root);
        world.set_parent(leaf, mid);

        let desc = world.collect_descendants(root);
        assert_eq!(desc.len(), 2);
        // Depth-first: mid comes before leaf.
        assert_eq!(desc[0], mid);
        assert_eq!(desc[1], leaf);
    }

    #[test]
    fn collect_descendants_dead_entity() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.despawn(entity);
        let desc = world.collect_descendants(entity);
        assert!(desc.is_empty());
    }

    #[test]
    fn malformed_cycle_is_bounded_across_hierarchy_operations() {
        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");

        let first = world.spawn();
        let second = world.spawn();
        let outsider = world.spawn();
        world.add_component(first, Parent(second));
        world.add_component(second, Parent(first));
        world.add_component(first, Children(smallvec::smallvec![second]));
        world.add_component(second, Children(smallvec::smallvec![first]));

        assert_eq!(
            world.validate_parent_assignment(outsider, first),
            Err(SetParentError::Cycle)
        );
        assert_eq!(world.collect_descendants(first), vec![second]);

        world.set_active(first, false);
        assert!(world.get::<Disabled>(first).is_some());
        assert!(world.get::<DisabledByParent>(first).is_none());
        assert!(world
            .get::<DisabledByParent>(second)
            .is_some_and(|state| state.0));
        world.set_active(first, true);
        assert!(!world
            .get::<DisabledByParent>(second)
            .is_some_and(|state| state.0));

        let cloned = world.clone_entity_recursive(first, None, None).unwrap();
        assert_eq!(world.collect_descendants(cloned).len(), 1);
        assert_eq!(world.alive_count(), 5);

        world.despawn_recursive(first);
        assert!(!world.is_alive(first));
        assert!(!world.is_alive(second));
        assert!(world.is_alive(outsider));

        world.despawn_recursive(cloned);
        assert_eq!(world.alive_count(), 1);
    }

    #[test]
    fn deep_hierarchy_operations_are_stack_safe() {
        const ENTITY_COUNT: usize = 4_096;

        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let entities = build_chain(&mut world, ENTITY_COUNT);
        let root = entities[0];
        let leaf = entities[ENTITY_COUNT - 1];

        let descendants = world.collect_descendants(root);
        assert_eq!(descendants.len(), ENTITY_COUNT - 1);
        assert_eq!(descendants.last(), Some(&leaf));

        world.set_active(root, false);
        assert!(world
            .get::<DisabledByParent>(leaf)
            .is_some_and(|state| state.0));
        world.set_active(root, true);
        assert!(!world
            .get::<DisabledByParent>(leaf)
            .is_some_and(|state| state.0));

        let cloned = world.clone_entity_recursive(root, None, None).unwrap();
        assert_eq!(world.collect_descendants(cloned).len(), ENTITY_COUNT - 1);

        world.despawn_recursive(root);
        assert!(entities.iter().all(|entity| !world.is_alive(*entity)));
        assert_eq!(world.alive_count(), ENTITY_COUNT as u32);

        world.despawn_recursive(cloned);
        assert_eq!(world.alive_count(), 0);
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Tag(u32);

    #[test]
    fn clone_recursive_into_roots_at_reserved_entity() {
        let mut world = setup_world();
        world.register_component::<Tag>("Tag");

        // A prototype: root plus one child, each carrying a Tag value.
        let proto = world.spawn();
        world.add_component(proto, Tag(7));
        let proto_child = world.spawn();
        world.add_component(proto_child, Tag(9));
        world.set_parent(proto_child, proto);

        // A reserved id is alive immediately but carries no components yet.
        let reserved = world.reserve_entity();
        assert!(world.is_alive(reserved));
        assert!(world.get_component::<Tag>(reserved).is_none());

        // Cloning the prototype subtree roots at the exact reserved id.
        let rooted = world
            .clone_entity_recursive_into(proto, reserved, None)
            .expect("clone into reserved root");
        assert_eq!(rooted, reserved);

        // The reserved root now carries the prototype's component...
        assert_eq!(world.get_component::<Tag>(reserved).unwrap().0, 7);
        // ...and the child subtree was rebuilt beneath it as a fresh entity.
        let kids = world.get_component::<Children>(reserved).unwrap().0.clone();
        assert_eq!(kids.len(), 1);
        assert_ne!(kids[0], proto_child, "the child clone is a fresh entity");
        assert_eq!(world.get_component::<Tag>(kids[0]).unwrap().0, 9);

        // The prototype is untouched (independent copy).
        assert_eq!(world.get_component::<Tag>(proto).unwrap().0, 7);
    }
}
