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

use acacia_core::{ComponentTypeId, Entity};

use crate::change_detection::ConsumerId;
use crate::hierarchy::{Children, Parent};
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
    /// Mirrors [`World::propagate_transforms`] (3D): uses dirty-flag
    /// optimization to skip subtrees whose `LocalTransform2D` is clean and
    /// whose parent's `GlobalTransform2D` did not change this frame. Operates
    /// on disjoint archetypes from the 3D propagation so the two systems can
    /// run in parallel.
    pub fn propagate_transforms_2d(&mut self) {
        let local_tid = ComponentTypeId::of::<LocalTransform2D>();
        let global_tid = ComponentTypeId::of::<GlobalTransform2D>();
        let children_tid = ComponentTypeId::of::<Children>();
        let parent_tid = ComponentTypeId::of::<Parent>();

        // Collect root entities: have LocalTransform2D, do NOT have Parent.
        let mut roots = Vec::new();
        for table in self.archetypes().tables_iter() {
            if table.has_component(local_tid) && !table.has_component(parent_tid) {
                roots.extend_from_slice(table.entities());
            }
        }

        let mut child_stack = Vec::new();

        // For each root: parent_changed = false (no parent).
        // If the root's LocalTransform2D is dirty, rewrite GlobalTransform2D
        // and mark parent_changed = true for the subtree. Otherwise skip.
        for root in roots {
            let dirty = self.is_local_transform_2d_dirty(root, local_tid);
            let mut global_changed = false;
            if dirty {
                let local = match self.get_component_by_id::<LocalTransform2D>(root, local_tid) {
                    Some(lt) => *lt,
                    None => continue,
                };
                let global = GlobalTransform2D {
                    position: local.position,
                    rotation: local.rotation,
                    scale: local.scale,
                };
                global_changed =
                    self.write_global_transform_2d_if_changed(root, global, global_tid);
            }
            self.propagate_children_2d(
                root,
                global_changed,
                local_tid,
                global_tid,
                children_tid,
                &mut child_stack,
            );
        }
    }

    fn propagate_children_2d(
        &mut self,
        entity: Entity,
        parent_changed: bool,
        local_tid: ComponentTypeId,
        global_tid: ComponentTypeId,
        children_tid: ComponentTypeId,
        child_stack: &mut Vec<(Entity, Entity, bool)>,
    ) {
        self.enqueue_transform_children_2d(child_stack, entity, parent_changed, children_tid);

        while let Some((parent, child, parent_changed)) = child_stack.pop() {
            if !self.is_alive(child) {
                continue;
            }

            let needs_update = parent_changed || self.is_local_transform_2d_dirty(child, local_tid);

            if needs_update {
                let child_local =
                    match self.get_component_by_id::<LocalTransform2D>(child, local_tid) {
                        Some(lt) => *lt,
                        None => continue,
                    };

                let parent_global =
                    match self.get_component_by_id::<GlobalTransform2D>(parent, global_tid) {
                        Some(gt) => *gt,
                        None => continue,
                    };

                let child_global = combine_2d(&parent_global, &child_local);
                let global_changed =
                    self.write_global_transform_2d_if_changed(child, child_global, global_tid);
                self.enqueue_transform_children_2d(
                    child_stack,
                    child,
                    global_changed,
                    children_tid,
                );
                continue;
            }

            self.enqueue_transform_children_2d(child_stack, child, needs_update, children_tid);
        }
    }

    fn enqueue_transform_children_2d(
        &self,
        child_stack: &mut Vec<(Entity, Entity, bool)>,
        parent: Entity,
        parent_changed: bool,
        children_tid: ComponentTypeId,
    ) {
        if let Some(children) = self.get_component_by_id::<Children>(parent, children_tid) {
            child_stack.reserve(children.0.len());
            for &child in children.0.iter().rev() {
                child_stack.push((parent, child, parent_changed));
            }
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

    /// Return `true` if the entity's `LocalTransform2D` has been mutated or
    /// added since the last time change bits were cleared.
    ///
    /// Uses the broadcast consumer (id 0) which is always present.
    fn is_local_transform_2d_dirty(&self, entity: Entity, local_tid: ComponentTypeId) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let broadcast = ConsumerId(0);
        let meta = self.entity_meta(entity);
        let table = self.archetypes().get(meta.archetype_id);

        let dirty = table
            .dirty_bits(local_tid, broadcast)
            .is_some_and(|bv| bv.test(meta.row as usize));
        let added = table
            .added_bits(local_tid, broadcast)
            .is_some_and(|bv| bv.test(meta.row as usize));

        dirty || added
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

    use crate::change_detection::ConsumerId;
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

    fn global_transform_changed(world: &World, entity: Entity) -> bool {
        let meta = world.entity_meta(entity);
        let table = world.archetypes().get(meta.archetype_id);
        let tid = ComponentTypeId::of::<GlobalTransform2D>();
        let consumer = ConsumerId(0);
        table
            .dirty_bits(tid, consumer)
            .is_some_and(|bv| bv.test(meta.row as usize))
            || table
                .added_bits(tid, consumer)
                .is_some_and(|bv| bv.test(meta.row as usize))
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

        // New frame: only the parent is dirty; the child is clean.
        world.clear_change_bits();
        world.add_component(parent, at(Vec2::new(100.0, 0.0)));
        world.propagate_transforms_2d();

        let g1 = world.get_component::<GlobalTransform2D>(child).unwrap();
        assert!(approx_eq(g1.position.x, 105.0));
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
        world.clear_change_bits();

        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        world.propagate_transforms_2d();

        assert!(!global_transform_changed(&world, parent));
        assert!(!global_transform_changed(&world, child));
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position
                .x,
            15.0,
        ));
    }

    /// Nothing is dirty after a clear, so a clean subtree is pruned. We prove it
    /// by poking the child's `GlobalTransform2D` via `get_component_mut` (which
    /// does NOT set change bits) and asserting the sentinel survives.
    #[test]
    fn clean_subtree_is_pruned() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec2::new(10.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec2::new(5.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_2d();
        world.clear_change_bits();

        world
            .get_component_mut::<GlobalTransform2D>(child)
            .unwrap()
            .position = Vec2::new(999.0, 999.0);

        world.propagate_transforms_2d();

        let g = world.get_component::<GlobalTransform2D>(child).unwrap();
        assert!(approx_eq(g.position.x, 999.0));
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

        world.clear_change_bits();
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

        // Clear so the parent is clean (never gets a global this pass); dirty
        // only the child.
        world.clear_change_bits();
        world.add_component(child, at(Vec2::new(7.0, 0.0)));

        world.propagate_transforms_2d();

        assert!(world.get_component::<GlobalTransform2D>(parent).is_none());
        assert!(world.get_component::<GlobalTransform2D>(child).is_none());
    }
}
