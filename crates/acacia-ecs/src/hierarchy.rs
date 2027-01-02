use acacia_core::__private::collections::HashSet;
use alloc::{vec, vec::Vec};
use core::fmt;

use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use acacia_core::{ComponentTypeId, Entity};
#[cfg(feature = "dimension-3d")]
use acacia_core::{Quaternion, Vector3};
use acacia_derive::Component;
use smallvec::SmallVec;

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::command::Bundle;
use crate::disable::Disabled;
use crate::node_guard::NodeGuardHooks;
#[cfg(feature = "dimension-2d")]
use crate::transform2d::Transform2D;
#[cfg(feature = "dimension-3d")]
use crate::transform3d::Transform3D;
use crate::world::World;

/// Marks an entity as a child of another entity. A clone leaves it off the
/// copy and rebuilds the copy's hierarchy itself.
#[derive(Component)]
#[component(clone = skip)]
pub struct Parent(pub Entity);

/// Stores the list of children for an entity. Inline-optimized for up to 8
/// children. A clone leaves it off the copy and rebuilds the copy's
/// hierarchy itself.
#[derive(Component)]
#[component(clone = skip)]
pub struct Children(pub SmallVec<[Entity; 8]>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SetParentError {
    #[error("child entity is not alive")]
    ChildNotAlive,
    #[error("parent entity is not alive")]
    ParentNotAlive,
    #[error("an entity cannot be its own parent")]
    SelfParent,
    #[error("parent assignment would create a hierarchy cycle")]
    Cycle,
}

/// A component that prevents an entity subtree from being deep-cloned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecursiveCloneBlocker {
    pub entity: Entity,
    pub component_name: &'static str,
}

impl fmt::Display for RecursiveCloneBlocker {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "component '{}' on entity {:?} refuses to be copied",
            self.component_name, self.entity
        )
    }
}

struct RecursiveClonePlanEntry {
    source: Entity,
    parent_index: Option<usize>,
    component_type_ids: Vec<ComponentTypeId>,
}

impl World {
    /// Validate a parent assignment without mutating the hierarchy.
    pub fn validate_parent_assignment(&self, child: Entity, parent: Entity) -> Result<(), SetParentError> {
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
        self.attach(child, parent, None);
    }

    /// Spawn `bundle` as the last child of `parent`, without searching the
    /// parent's list for the child: many children cost the same each.
    ///
    /// # Panics
    ///
    /// Panics if `parent` is not alive.
    pub(crate) fn spawn_child<B: Bundle>(&mut self, parent: Entity, bundle: B) -> Entity {
        let before = self.change_cursor();
        let child = self.spawn_bundle(bundle);
        self.attach(child, parent, Some(before));
        child
    }

    /// [`Self::set_parent`]. `unlisted_at` is a moment at which no `Children`
    /// list held `child`; a list nobody wrote since does not hold it either.
    fn attach(&mut self, child: Entity, parent: Entity, unlisted_at: Option<ChangeCursor>) {
        if let Err(error) = self.validate_parent_assignment(child, parent) {
            panic!("{error}");
        }

        // Detach from old parent, if any.
        let old_parent = self.get_component::<Parent>(child).map(|p| p.0);
        if let Some(old) = old_parent
            && let Some(mut children) = self.get_component_mut::<Children>(old)
        {
            children.0.retain(|e| *e != child);
            let empty = children.0.is_empty();
            if empty {
                self.remove_component::<Children>(old);
            }
        }

        let parent_disabled = self.get::<Disabled>(parent).is_some() || self.is_disabled_by_parent(parent);

        // Reparenting overwrites `Parent` in place without moving the child.
        self.insert(child, Parent(parent));
        self.set_disabled_by_parent(child, parent_disabled);

        let may_be_listed = unlisted_at.is_none_or(|at| {
            let since = self.change_read(&ChangeReader::from_cursor(at));
            self.component_change_by_id(parent, ComponentTypeId::of::<Children>(), since)
                .is_some_and(|change| change.added || change.changed)
        });
        if let Some(mut children) = self.get_component_mut::<Children>(parent) {
            if !may_be_listed || !children.0.contains(&child) {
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

        let on_set_parent = self.get_resource::<NodeGuardHooks>().map(|hooks| hooks.on_set_parent);
        if let Some(on_set_parent) = on_set_parent {
            on_set_parent(self, child);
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

        if let Some(mut children) = self.get_component_mut::<Children>(parent) {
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

        // A detached node has no disabled ancestor.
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
        if let Some(parent) = self.get_component::<Parent>(entity).map(|value| value.0)
            && self.is_alive(parent)
        {
            let empty = if let Some(mut children) = self.get_component_mut::<Children>(parent) {
                children.0.retain(|child| *child != entity);
                children.0.is_empty()
            } else {
                false
            };
            if empty {
                self.remove_component::<Children>(parent);
            }
        }

        let children = self
            .get_component::<Children>(entity)
            .map(|children| children.0.clone())
            .unwrap_or_default();
        for child in children {
            if !self.is_alive(child) || self.get_component::<Parent>(child).map(|parent| parent.0) != Some(entity) {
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

    fn mark_hierarchy_transform_dirty(&mut self, _entity: Entity) {
        #[cfg(feature = "dimension-2d")]
        if let Some(mut transform) = self.get_component_mut::<Transform2D>(_entity) {
            transform.mark_changed();
        }
        #[cfg(feature = "dimension-3d")]
        if let Some(mut transform) = self.get_component_mut::<Transform3D>(_entity) {
            transform.mark_changed();
        }
    }

    fn recursive_clone_plan(&self, source: Entity) -> Option<Vec<RecursiveClonePlanEntry>> {
        if !self.is_alive(source) {
            return None;
        }

        let mut plan = vec![RecursiveClonePlanEntry {
            source,
            parent_index: None,
            component_type_ids: self.cloned_component_type_ids(source),
        }];
        let mut visited = HashSet::new();
        visited.insert(source);
        let mut stack: Vec<(Entity, usize)> = self
            .get_component::<Children>(source)
            .map(|children| children.0.iter().rev().copied().map(|child| (child, 0)).collect())
            .unwrap_or_default();

        while let Some((entity, parent_index)) = stack.pop() {
            if !self.is_alive(entity) || !visited.insert(entity) || self.is_left_out_of_copies(entity) {
                continue;
            }

            let entity_index = plan.len();
            plan.push(RecursiveClonePlanEntry {
                source: entity,
                parent_index: Some(parent_index),
                component_type_ids: self.cloned_component_type_ids(entity),
            });
            if let Some(children) = self.get_component::<Children>(entity) {
                stack.extend(children.0.iter().rev().copied().map(|child| (child, entity_index)));
            }
        }

        Some(plan)
    }

    fn clone_recursive_descendants_from_plan(&mut self, plan: &[RecursiveClonePlanEntry], cloned_root: Entity) {
        let mut cloned_entities = Vec::with_capacity(plan.len());
        cloned_entities.push(Some(cloned_root));

        for entry in &plan[1..] {
            let cloned = entry
                .parent_index
                .and_then(|parent_index| cloned_entities[parent_index])
                .filter(|_| self.is_alive(entry.source))
                .map(|cloned_parent| {
                    let cloned_child = self.clone_single_entity(entry.source, &entry.component_type_ids);
                    self.set_parent(cloned_child, cloned_parent);
                    cloned_child
                });
            cloned_entities.push(cloned);
        }
    }

    /// Return the first component that would prevent a deep clone of `source`'s
    /// subtree, or `None` when every component the clone carries is declared
    /// copy. A component declared never blocks anywhere in the subtree; one
    /// declared skip_entity blocks only on `source` itself, since a clone of
    /// an ancestor leaves its entity out. Dead source entities also return
    /// `None` because cloning them is a no-op.
    pub fn recursive_clone_blocker(&self, source: Entity) -> Option<RecursiveCloneBlocker> {
        self.recursive_clone_plan(source)?.into_iter().find_map(|entry| {
            self.unclonable_component_name(&entry.component_type_ids)
                .map(|component_name| RecursiveCloneBlocker {
                    entity: entry.source,
                    component_name,
                })
        })
    }

    /// Deep-clone an entity and its entire subtree. Returns the root of the
    /// cloned subtree, or `None` if `source` is dead.
    ///
    /// - `parent`: if `Some`, the clone is attached as a child.
    ///
    /// Each component follows its [`Component::CLONE`] declaration: copied,
    /// left off the copy, or, for skip_entity, its entity and subtree left
    /// out; cloning panics on a component that refuses to be copied (check
    /// [`Self::recursive_clone_blocker`] first). The `Parent` and `Children`
    /// components are declared skip and rebuilt to reflect the cloned
    /// hierarchy. Once every copy exists, the entities copied components hold
    /// are redirected: a target inside the subtree becomes its copy, a target
    /// outside stays.
    ///
    /// [`Component::CLONE`]: crate::component::Component::CLONE
    pub fn clone_entity_recursive(&mut self, source: Entity, parent: Option<Entity>) -> Option<Entity> {
        self.clone_entity_recursive_with(source, parent, |_, _| {})
    }

    #[cfg(feature = "dimension-3d")]
    pub fn clone_entity_recursive_with_transform_3d(
        &mut self,
        source: Entity,
        parent: Option<Entity>,
        position: Vector3,
        rotation: Quaternion,
    ) -> Option<Entity> {
        self.clone_entity_recursive_with(source, parent, move |world, root| {
            if let Some(mut transform) = world.get_component_mut::<Transform3D>(root) {
                transform.position = position;
                transform.rotation = rotation;
            }
        })
    }

    fn clone_entity_recursive_with(
        &mut self,
        source: Entity,
        parent: Option<Entity>,
        update_root: impl FnOnce(&mut World, Entity),
    ) -> Option<Entity> {
        let clone_plan = self.recursive_clone_plan(source)?;

        self.with_recursive_clone_scope(|world| {
            let cloned_root = world.clone_single_entity(source, &clone_plan[0].component_type_ids);

            update_root(world, cloned_root);

            // Set parent on root clone.
            if let Some(p) = parent
                && world.is_alive(p)
            {
                world.set_parent(cloned_root, p);
            }

            world.clone_recursive_descendants_from_plan(&clone_plan, cloned_root);
            world.map_recursive_clone_entities();

            Some(cloned_root)
        })
    }

    /// Run `operation` inside one recursive-clone scope, closing the scope on
    /// the normal and the panic path alike.
    fn with_recursive_clone_scope<R>(&mut self, operation: impl FnOnce(&mut World) -> R) -> R {
        self.begin_recursive_clone_scope();
        let result = catch_unwind(AssertUnwindSafe(|| operation(self)));
        self.end_recursive_clone_scope();
        match result {
            Ok(result) => result,
            Err(payload) => resume_unwind(payload),
        }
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
    /// flush, produces the deep clone (each component following its clone
    /// declaration) rooted at that exact id. The clone fires the same clone
    /// observers, records the same recursive-clone scope and redirects the
    /// same entity references as `clone_entity_recursive`; only the root
    /// allocation differs.
    ///
    /// The root's `Parent`/`Children` edges are not copied from `source`
    /// (hierarchy is rebuilt); attach the clone under a parent with a separate
    /// `set_parent`. Descendants are cloned as fresh entities.
    pub fn clone_entity_recursive_into(&mut self, source: Entity, root: Entity) -> Option<Entity> {
        if !self.is_alive(root) {
            return None;
        }
        let clone_plan = self.recursive_clone_plan(source)?;

        self.with_recursive_clone_scope(|world| {
            // Materialize a reserved root into the empty archetype before copying
            // components onto it; a no-op for an already-materialized entity.
            world.flush_reserved_entity(root);
            world.clone_components_onto(source, root, &clone_plan[0].component_type_ids);
            world.clone_recursive_descendants_from_plan(&clone_plan, root);
            world.map_recursive_clone_entities();

            Some(root)
        })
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

    /// [`Self::despawn_recursive`] each of `doomed`, taking those that are
    /// children of `parent` off its list in one pass first.
    pub(crate) fn despawn_children(&mut self, parent: Entity, doomed: &[Entity]) {
        let listed: HashSet<Entity> = doomed.iter().copied().collect();
        let holds_any = |children: &Children| children.0.iter().any(|child| listed.contains(child));
        if self
            .get_component::<Children>(parent)
            .is_some_and(|children| holds_any(&children))
            && let Some(mut children) = self.get_component_mut::<Children>(parent)
        {
            children.0.retain(|child| !listed.contains(child));
            let empty = children.0.is_empty();
            if empty {
                self.remove_component::<Children>(parent);
            }
        }
        for &entity in doomed {
            self.despawn_recursive(entity);
        }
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

        let mut visited = HashSet::new();
        visited.insert(root);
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

    /// Register a delayed destroy for `root` and each of its current
    /// descendants: one timer per entity, all set to `delay_secs`.
    ///
    /// No-op if `root` is not alive.
    pub fn push_delayed_destroy_recursive(&mut self, root: Entity, delay_secs: f32) {
        if !self.is_alive(root) {
            return;
        }
        let descendants = self.collect_descendants(root);
        self.push_delayed_destroy(root, delay_secs);
        for entity in descendants {
            self.push_delayed_destroy(entity, delay_secs);
        }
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
#[path = "tests/hierarchy/mod.rs"]
mod tests;
