//! 2D transform components and propagation.
//!
//! Parallel to [`crate::transform`] (3D) but with `Vec2` positions, scalar
//! rotation in radians, and `glam::Affine2` for composition. Entities with
//! `LocalTransform2D` live in disjoint archetypes from entities with the 3D
//! `LocalTransform3D`, so [`World::propagate_transforms_2d`] and
//! [`World::propagate_transforms`] never touch the same entity and can be
//! scheduled in parallel.
//!
//! The Acacia engine uses `+Y up` (matches the 3D side). Rotation is in
//! radians on the Rust side; C# wrappers convert to/from degrees.

use acacia_derive::Component;
use glam::{Affine2, Vec2};
use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
use crate::world::World;

/// 2D affine transform (rotation+scale matrix + translation).
///
/// Alias for [`glam::Affine2`] so the public Acacia API matches the spec
/// naming. `Affine2D = Mat2 + Vec2`; composition is `2x2` matmul + vec add,
/// cheaper than the 3D `Affine3A` 4x4 form.
pub use glam::Affine2 as Affine2D;

/// Parent-relative 2D transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct LocalTransform2D {
    pub position: Vec2,
    /// Rotation in radians. C# bindings expose this as degrees.
    pub rotation: f32,
    pub scale: Vec2,
}

impl LocalTransform2D {
    pub fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Build the 2x3 affine matrix for this local transform.
    pub fn affine(&self) -> Affine2D {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Promote a local transform to a global transform verbatim (no parent).
    pub fn to_global(&self) -> GlobalTransform2D {
        GlobalTransform2D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }
}

impl Default for LocalTransform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space 2D transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct GlobalTransform2D {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl GlobalTransform2D {
    pub fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Build the 2x3 affine matrix for this global transform.
    pub fn affine(&self) -> Affine2D {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies (see
    /// [`combine_2d`]), exposed so callers outside this crate (e.g. the
    /// scripting read-through overlay) can recompute a world transform from an
    /// overlaid local transform without duplicating the affine math. It inherits
    /// `combine_2d`'s negative-scale caveat verbatim.
    pub fn combined_with_local(&self, child: &LocalTransform2D) -> GlobalTransform2D {
        combine_2d(self, child)
    }
}

impl Default for GlobalTransform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Combine a parent's world-space transform with a child's local-space
/// transform to produce the child's world-space transform.
///
/// **Lossy under negative scale**: the decomposition `(scale, angle,
/// translation) <- Affine2` can collapse a horizontal flip (`scale.x < 0`)
/// into a 180° rotation with `scale.x > 0`. Flip is the renderer's
/// responsibility via `SpriteRenderer.flip_x` / `flip_y`.
pub(crate) fn combine_2d(
    parent: &GlobalTransform2D,
    child: &LocalTransform2D,
) -> GlobalTransform2D {
    let combined = parent.affine() * child.affine();
    let (scale, angle, translation) = combined.to_scale_angle_translation();
    GlobalTransform2D {
        position: translation,
        rotation: angle,
        scale,
    }
}

impl World {
    /// Propagate `LocalTransform2D`s through the hierarchy to compute
    /// `GlobalTransform2D`s.
    ///
    /// Mirrors [`World::propagate_transforms`] (3D): starts from changed local
    /// transforms and parent assignments, without visiting clean roots or
    /// unrelated child links.
    pub fn propagate_transforms_2d(&mut self) {
        let read = self.change_read(&self.transform_2d_changes);
        let local_tid = ComponentTypeId::of::<LocalTransform2D>();
        let global_tid = ComponentTypeId::of::<GlobalTransform2D>();
        let children_tid = ComponentTypeId::of::<Children>();
        let parent_tid = ComponentTypeId::of::<Parent>();
        let mut dirty = HashSet::new();
        dirty.extend(
            self.iter_component_changes_by_id(local_tid, read)
                .map(|change| change.entity),
        );
        dirty.extend(
            self.iter_component_changes_by_id(parent_tid, read)
                .map(|change| change.entity)
                .filter(|entity| self.get_component::<LocalTransform2D>(*entity).is_some()),
        );

        let mut dirty: Vec<_> = dirty.into_iter().collect();
        sort_entities_by_hierarchy_depth(self, &mut dirty, parent_tid);
        let mut propagated = HashSet::new();
        let mut child_stack = Vec::new();
        for entity in dirty {
            if !self.is_alive(entity) || propagated.contains(&entity) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform2D>(entity, local_tid)
                .copied()
            else {
                continue;
            };
            let global = if let Some(parent) = self
                .get_component_by_id::<Parent>(entity, parent_tid)
                .map(|parent| parent.0)
            {
                let Some(parent_global) = self
                    .get_component_by_id::<GlobalTransform2D>(parent, global_tid)
                    .copied()
                else {
                    continue;
                };
                combine_2d(&parent_global, &local)
            } else {
                local.to_global()
            };

            propagated.insert(entity);
            if self.write_global_transform_2d_if_changed(entity, global, global_tid) {
                self.propagate_changed_children_2d(
                    entity,
                    local_tid,
                    global_tid,
                    children_tid,
                    &mut child_stack,
                    &mut propagated,
                );
            }
        }
        self.transform_2d_changes.advance_to(read.through());
    }

    fn propagate_changed_children_2d(
        &mut self,
        entity: Entity,
        local_tid: ComponentTypeId,
        global_tid: ComponentTypeId,
        children_tid: ComponentTypeId,
        child_stack: &mut Vec<(Entity, Entity)>,
        propagated: &mut HashSet<Entity>,
    ) {
        self.enqueue_transform_children_2d(child_stack, entity, children_tid);
        while let Some((parent, child)) = child_stack.pop() {
            if !self.is_alive(child) || !propagated.insert(child) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform2D>(child, local_tid)
                .copied()
            else {
                continue;
            };
            let Some(parent_global) = self
                .get_component_by_id::<GlobalTransform2D>(parent, global_tid)
                .copied()
            else {
                continue;
            };
            let global = combine_2d(&parent_global, &local);
            if self.write_global_transform_2d_if_changed(child, global, global_tid) {
                self.enqueue_transform_children_2d(child_stack, child, children_tid);
            }
        }
    }

    fn enqueue_transform_children_2d(
        &self,
        child_stack: &mut Vec<(Entity, Entity)>,
        parent: Entity,
        children_tid: ComponentTypeId,
    ) {
        if let Some(children) = self.get_component_by_id::<Children>(parent, children_tid) {
            child_stack.reserve(children.0.len());
            child_stack.extend(children.0.iter().rev().map(|child| (parent, *child)));
        }
    }

    fn write_global_transform_2d_if_changed(
        &mut self,
        entity: Entity,
        global: GlobalTransform2D,
        global_tid: ComponentTypeId,
    ) -> bool {
        if self
            .get_component_by_id::<GlobalTransform2D>(entity, global_tid)
            .is_some_and(|existing| *existing == global)
        {
            return false;
        }
        self.add_component(entity, global);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use glam::Vec2;
    use smallvec::SmallVec;

    use crate::hierarchy::{Children, Parent};
    use crate::world::World;

    use super::{combine_2d, GlobalTransform2D, LocalTransform2D};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn vec2_approx_eq(a: Vec2, b: Vec2) -> bool {
        approx_eq(a.x, b.x) && approx_eq(a.y, b.y)
    }

    #[test]
    fn root_identity_propagation() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.add_component(entity, LocalTransform2D::identity());

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(entity)
            .expect("GlobalTransform2D should be present after propagation");
        assert!(vec2_approx_eq(global.position, Vec2::ZERO));
        assert!(vec2_approx_eq(global.scale, Vec2::ONE));
    }

    #[test]
    fn root_with_offset() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::new(1.0, 2.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(entity)
            .expect("GlobalTransform2D should be present");
        assert!(vec2_approx_eq(global.position, Vec2::new(1.0, 2.0)));
    }

    #[test]
    fn single_child_translation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform2D {
                position: Vec2::new(10.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform2D {
                position: Vec2::new(5.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(child)
            .expect("Child should have GlobalTransform2D");
        assert!(vec2_approx_eq(global.position, Vec2::new(15.0, 0.0)));
    }

    #[test]
    fn three_level_propagation() {
        let mut world = setup_world();

        let grandparent = world.spawn();
        world.add_component(
            grandparent,
            LocalTransform2D {
                position: Vec2::new(1.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform2D {
                position: Vec2::new(2.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.add_component(parent, Parent(grandparent));
        world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform2D {
                position: Vec2::new(3.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(child)
            .expect("Child should have GlobalTransform2D");
        assert!(vec2_approx_eq(global.position, Vec2::new(6.0, 0.0)));
    }

    #[test]
    fn rotation_propagation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform2D {
                position: Vec2::ZERO,
                rotation: FRAC_PI_2, // 90 degrees
                scale: Vec2::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform2D {
                position: Vec2::new(1.0, 0.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(child)
            .expect("Child should have GlobalTransform2D");
        // 90deg rotates +X to +Y under +Y up convention.
        assert!(
            vec2_approx_eq(global.position, Vec2::new(0.0, 1.0)),
            "Expected (0, 1), got {:?}",
            global.position
        );
    }

    #[test]
    fn scale_inheritance() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform2D {
                position: Vec2::ZERO,
                rotation: 0.0,
                scale: Vec2::new(2.0, 2.0),
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform2D {
                position: Vec2::new(1.0, 1.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        let global = world
            .get_component::<GlobalTransform2D>(child)
            .expect("Child should have GlobalTransform2D");
        assert!(
            vec2_approx_eq(global.position, Vec2::new(2.0, 2.0)),
            "Expected position (2, 2), got {:?}",
            global.position
        );
        assert!(
            vec2_approx_eq(global.scale, Vec2::new(2.0, 2.0)),
            "Expected scale (2, 2), got {:?}",
            global.scale
        );
    }

    #[test]
    fn combine_identity_is_noop() {
        let identity_global = GlobalTransform2D::identity();
        let identity_local = LocalTransform2D::identity();

        let local_with_offset = LocalTransform2D {
            position: Vec2::new(3.0, 4.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        };

        let result = combine_2d(&identity_global, &local_with_offset);
        assert!(vec2_approx_eq(result.position, local_with_offset.position));
        assert!(vec2_approx_eq(result.scale, local_with_offset.scale));

        let global_with_offset = GlobalTransform2D {
            position: Vec2::new(7.0, 8.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        };

        let result2 = combine_2d(&global_with_offset, &identity_local);
        assert!(vec2_approx_eq(
            result2.position,
            global_with_offset.position
        ));
        assert!(vec2_approx_eq(result2.scale, global_with_offset.scale));
    }

    #[test]
    fn serde_round_trip_local_transform_2d() {
        let lt = LocalTransform2D {
            position: Vec2::new(1.0, 2.0),
            rotation: 0.5,
            scale: Vec2::new(1.0, 1.0),
        };
        let toml_str = toml::to_string(&lt).unwrap();
        let deserialized: LocalTransform2D = toml::from_str(&toml_str).unwrap();
        assert_eq!(lt, deserialized);
    }

    #[test]
    fn serde_round_trip_global_transform_2d() {
        let gt = GlobalTransform2D {
            position: Vec2::new(4.0, 5.0),
            rotation: 1.5,
            scale: Vec2::new(2.0, 2.0),
        };
        let toml_str = toml::to_string(&gt).unwrap();
        let deserialized: GlobalTransform2D = toml::from_str(&toml_str).unwrap();
        assert_eq!(gt, deserialized);
    }
}

#[cfg(test)]
mod dirty_flag_tests {
    //! Coverage for the dirty-flag optimization and incomplete-hierarchy guard
    //! branches in `propagate_transforms_2d` / `propagate_children_2d` that the
    //! happy-path tests above never reach.

    use acacia_core::{ComponentTypeId, Entity};
    use glam::Vec2;
    use smallvec::SmallVec;

    use crate::change_detection::{ChangeRead, ChangeReader};
    use crate::hierarchy::{Children, Parent};
    use crate::world::World;

    use super::{GlobalTransform2D, LocalTransform2D};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn at(position: Vec2) -> LocalTransform2D {
        LocalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    fn global_transform_changed(world: &World, entity: Entity, read: ChangeRead) -> bool {
        let tid = ComponentTypeId::of::<GlobalTransform2D>();
        world
            .component_change_by_id(entity, tid, read)
            .is_some_and(|change| change.added || change.changed)
    }

    /// Parent moves while the child's `LocalTransform2D` stays clean: the
    /// `parent_changed` branch must still recompute the child.
    #[test]
    fn parent_change_forces_clean_child_update() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();
        let g0 = *world.get_component::<GlobalTransform2D>(child).unwrap();
        assert!(approx_eq(g0.position.x, 15.0));

        // New frame: only the parent changes; the child stays clean.
        world.add_component(parent, at(Vec2::new(100.0, 0.0)));
        world.propagate_transforms_2d();

        let g1 = world.get_component::<GlobalTransform2D>(child).unwrap();
        assert!(approx_eq(g1.position.x, 105.0));
    }

    #[test]
    fn reparent_and_detach_recompute_clean_local_transform() {
        let mut world = setup_world();
        let first = world.spawn();
        world.add_component(first, at(Vec2::new(10.0, 0.0)));
        let second = world.spawn();
        world.add_component(second, at(Vec2::new(100.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.set_parent(child, first);
        world.propagate_transforms_2d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position
                .x,
            15.0
        ));

        world.set_parent(child, second);
        world.propagate_transforms_2d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position
                .x,
            105.0
        ));

        world.remove_parent(child);
        world.propagate_transforms_2d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position
                .x,
            5.0
        ));
    }

    #[test]
    fn unchanged_dirty_root_does_not_rewrite_global_transforms() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();
        let reader = ChangeReader::from_cursor(world.change_cursor());

        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        world.propagate_transforms_2d();
        let read = world.change_read(&reader);

        assert!(!global_transform_changed(&world, parent, read));
        assert!(!global_transform_changed(&world, child, read));
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position
                .x,
            15.0,
        ));
    }

    /// Nothing changed since the last propagation, so a clean subtree is
    /// pruned without rewriting its global transforms.
    #[test]
    fn clean_subtree_does_not_rewrite_global_transforms() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();
        let reader = ChangeReader::from_cursor(world.change_cursor());

        world.propagate_transforms_2d();

        let read = world.change_read(&reader);
        assert!(!global_transform_changed(&world, parent, read));
        assert!(!global_transform_changed(&world, child, read));
    }

    /// A despawned child left dangling in the parent's `Children` list must be
    /// skipped without panicking.
    #[test]
    fn dead_child_in_hierarchy_is_skipped() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        assert!(world.despawn(child));
        assert!(!world.is_alive(child));

        world.add_component(parent, at(Vec2::new(20.0, 0.0)));
        world.propagate_transforms_2d();

        let pg = world.get_component::<GlobalTransform2D>(parent).unwrap();
        assert!(approx_eq(pg.position.x, 20.0));
    }

    /// A child listed in `Children` but missing its `LocalTransform2D` is
    /// skipped; the parent still propagates.
    #[test]
    fn child_without_local_transform_is_skipped() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();

        assert!(world.get_component::<GlobalTransform2D>(parent).is_some());
        assert!(world.get_component::<GlobalTransform2D>(child).is_none());
    }

    /// When a (clean) parent root has no `GlobalTransform2D` yet, a dirty child
    /// hits the missing-parent-global guard and is skipped.
    #[test]
    fn child_skipped_when_parent_global_missing() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        // Advance the propagation reader so the parent is clean (and never
        // gets a global this pass), then change only the child.
        let cursor = world.change_cursor();
        world.transform_2d_changes.advance_to(cursor);
        world.add_component(child, at(Vec2::new(7.0, 0.0)));

        world.propagate_transforms_2d();

        assert!(world.get_component::<GlobalTransform2D>(parent).is_none());
        assert!(world.get_component::<GlobalTransform2D>(child).is_none());
    }
}
