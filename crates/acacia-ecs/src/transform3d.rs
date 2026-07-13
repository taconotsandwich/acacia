use acacia_derive::Component;
use glam::{Affine3A, Quat, Vec3};
use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
use crate::world::World;

/// Parent-relative transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct LocalTransform3D {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl LocalTransform3D {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    pub fn to_global(&self) -> GlobalTransform3D {
        GlobalTransform3D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }
}

impl Default for LocalTransform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct GlobalTransform3D {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl GlobalTransform3D {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies, exposed so
    /// callers outside this crate (e.g. the scripting read-through overlay) can
    /// recompute a world transform from an overlaid local transform without
    /// duplicating the affine math.
    pub fn combined_with_local(&self, child: &LocalTransform3D) -> GlobalTransform3D {
        combine(self, child)
    }
}

impl Default for GlobalTransform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Combine a parent's world-space transform with a child's local-space transform
/// to produce the child's world-space transform.
pub(crate) fn combine(parent: &GlobalTransform3D, child: &LocalTransform3D) -> GlobalTransform3D {
    let parent_affine =
        Affine3A::from_scale_rotation_translation(parent.scale, parent.rotation, parent.position);
    let child_affine =
        Affine3A::from_scale_rotation_translation(child.scale, child.rotation, child.position);
    let combined = parent_affine * child_affine;
    let (scale, rotation, position) = combined.to_scale_rotation_translation();
    GlobalTransform3D {
        position,
        rotation,
        scale,
    }
}

impl World {
    /// Propagate LocalTransform3D components through the hierarchy to compute
    /// GlobalTransform3D components.
    ///
    /// Starts from changed local transforms and parent assignments. Clean
    /// roots and unrelated child links are not visited.
    pub fn propagate_transforms_3d(&mut self) {
        let read = self.change_read(&self.transform_3d_changes);
        let local_tid = ComponentTypeId::of::<LocalTransform3D>();
        let global_tid = ComponentTypeId::of::<GlobalTransform3D>();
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
                .filter(|entity| self.get_component::<LocalTransform3D>(*entity).is_some()),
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
                .get_component_by_id::<LocalTransform3D>(entity, local_tid)
                .copied()
            else {
                continue;
            };
            let global = if let Some(parent) = self
                .get_component_by_id::<Parent>(entity, parent_tid)
                .map(|parent| parent.0)
            {
                let Some(parent_global) = self
                    .get_component_by_id::<GlobalTransform3D>(parent, global_tid)
                    .copied()
                else {
                    continue;
                };
                combine(&parent_global, &local)
            } else {
                local.to_global()
            };

            propagated.insert(entity);
            if self.write_global_transform_3d_if_changed(entity, global, global_tid) {
                self.propagate_changed_children_3d(
                    entity,
                    local_tid,
                    global_tid,
                    children_tid,
                    &mut child_stack,
                    &mut propagated,
                );
            }
        }
        self.transform_3d_changes.advance_to(read.through());
    }

    fn propagate_changed_children_3d(
        &mut self,
        entity: Entity,
        local_tid: ComponentTypeId,
        global_tid: ComponentTypeId,
        children_tid: ComponentTypeId,
        child_stack: &mut Vec<(Entity, Entity)>,
        propagated: &mut HashSet<Entity>,
    ) {
        self.enqueue_transform_children_3d(child_stack, entity, children_tid);
        while let Some((parent, child)) = child_stack.pop() {
            if !self.is_alive(child) || !propagated.insert(child) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform3D>(child, local_tid)
                .copied()
            else {
                continue;
            };
            let Some(parent_global) = self
                .get_component_by_id::<GlobalTransform3D>(parent, global_tid)
                .copied()
            else {
                continue;
            };
            let global = combine(&parent_global, &local);
            if self.write_global_transform_3d_if_changed(child, global, global_tid) {
                self.enqueue_transform_children_3d(child_stack, child, children_tid);
            }
        }
    }

    fn enqueue_transform_children_3d(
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

    fn write_global_transform_3d_if_changed(
        &mut self,
        entity: Entity,
        global: GlobalTransform3D,
        global_tid: ComponentTypeId,
    ) -> bool {
        if self
            .get_component_by_id::<GlobalTransform3D>(entity, global_tid)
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

    use glam::{Quat, Vec3};
    use smallvec::SmallVec;

    use crate::hierarchy::{Children, Parent};
    use crate::world::World;

    use super::{combine, GlobalTransform3D, LocalTransform3D};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn vec3_approx_eq(a: Vec3, b: Vec3) -> bool {
        approx_eq(a.x, b.x) && approx_eq(a.y, b.y) && approx_eq(a.z, b.z)
    }

    #[test]
    fn root_identity_propagation() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(entity)
            .expect("GlobalTransform3D should be present after propagation");
        assert!(vec3_approx_eq(global.position, Vec3::ZERO));
        assert!(vec3_approx_eq(global.scale, Vec3::ONE));
    }

    #[test]
    fn root_with_offset() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(entity)
            .expect("GlobalTransform3D should be present");
        assert!(vec3_approx_eq(global.position, Vec3::new(1.0, 2.0, 3.0)));
    }

    #[test]
    fn single_child_translation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(5.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(child)
            .expect("Child should have GlobalTransform3D");
        assert!(vec3_approx_eq(global.position, Vec3::new(15.0, 0.0, 0.0)));
    }

    #[test]
    fn two_level_hierarchy() {
        let mut world = setup_world();

        let grandparent = world.spawn();
        world.add_component(
            grandparent,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(parent, Parent(grandparent));
        world.add_component(grandparent, Children(SmallVec::from_slice(&[parent])));

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(3.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(child)
            .expect("Child should have GlobalTransform3D");
        assert!(vec3_approx_eq(global.position, Vec3::new(6.0, 0.0, 0.0)));
    }

    #[test]
    fn rotation_propagation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_y(FRAC_PI_2),
                scale: Vec3::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(child)
            .expect("Child should have GlobalTransform3D");
        assert!(
            vec3_approx_eq(global.position, Vec3::new(0.0, 0.0, -1.0)),
            "Expected (0, 0, -1), got {:?}",
            global.position
        );
    }

    #[test]
    fn scale_inheritance() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(1.0, 1.0, 1.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(child)
            .expect("Child should have GlobalTransform3D");
        assert!(
            vec3_approx_eq(global.position, Vec3::new(2.0, 2.0, 2.0)),
            "Expected position (2, 2, 2), got {:?}",
            global.position
        );
        assert!(
            vec3_approx_eq(global.scale, Vec3::new(2.0, 2.0, 2.0)),
            "Expected scale (2, 2, 2), got {:?}",
            global.scale
        );
    }

    #[test]
    fn skips_entities_without_local_transform() {
        let mut world = setup_world();

        let entity = world.spawn();
        world.add_component(entity, GlobalTransform3D::identity());

        world.propagate_transforms_3d();

        let global = world
            .get_component::<GlobalTransform3D>(entity)
            .expect("GlobalTransform3D should still be present");
        assert!(vec3_approx_eq(global.position, Vec3::ZERO));
        assert!(vec3_approx_eq(global.scale, Vec3::ONE));
    }

    #[test]
    fn no_parent_treated_as_root() {
        let mut world = setup_world();

        let e1 = world.spawn();
        world.add_component(
            e1,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let e2 = world.spawn();
        world.add_component(
            e2,
            LocalTransform3D {
                position: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        world.propagate_transforms_3d();

        let g1 = world
            .get_component::<GlobalTransform3D>(e1)
            .expect("e1 should have GlobalTransform3D");
        let g2 = world
            .get_component::<GlobalTransform3D>(e2)
            .expect("e2 should have GlobalTransform3D");

        assert!(vec3_approx_eq(g1.position, Vec3::new(1.0, 0.0, 0.0)));
        assert!(vec3_approx_eq(g2.position, Vec3::new(0.0, 2.0, 0.0)));
    }

    #[test]
    fn multiple_independent_roots() {
        let mut world = setup_world();

        let root_a = world.spawn();
        world.add_component(
            root_a,
            LocalTransform3D {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child_a = world.spawn();
        world.add_component(
            child_a,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child_a, Parent(root_a));
        world.add_component(root_a, Children(SmallVec::from_slice(&[child_a])));

        let root_b = world.spawn();
        world.add_component(
            root_b,
            LocalTransform3D {
                position: Vec3::new(0.0, 20.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child_b = world.spawn();
        world.add_component(
            child_b,
            LocalTransform3D {
                position: Vec3::new(0.0, 5.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child_b, Parent(root_b));
        world.add_component(root_b, Children(SmallVec::from_slice(&[child_b])));

        world.propagate_transforms_3d();

        let ga = world
            .get_component::<GlobalTransform3D>(child_a)
            .expect("child_a should have GlobalTransform3D");
        let gb = world
            .get_component::<GlobalTransform3D>(child_b)
            .expect("child_b should have GlobalTransform3D");

        assert!(vec3_approx_eq(ga.position, Vec3::new(11.0, 0.0, 0.0)));
        assert!(vec3_approx_eq(gb.position, Vec3::new(0.0, 25.0, 0.0)));
    }

    #[test]
    fn combine_identity_is_noop() {
        let identity_global = GlobalTransform3D::identity();
        let identity_local = LocalTransform3D::identity();

        let local_with_offset = LocalTransform3D {
            position: Vec3::new(3.0, 4.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        let result = combine(&identity_global, &local_with_offset);
        assert!(
            vec3_approx_eq(result.position, local_with_offset.position),
            "combine(identity_global, local) position should match local"
        );
        assert!(
            vec3_approx_eq(result.scale, local_with_offset.scale),
            "combine(identity_global, local) scale should match local"
        );

        let global_with_offset = GlobalTransform3D {
            position: Vec3::new(7.0, 8.0, 9.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        let result2 = combine(&global_with_offset, &identity_local);
        assert!(
            vec3_approx_eq(result2.position, global_with_offset.position),
            "combine(global, identity_local) position should match global"
        );
        assert!(
            vec3_approx_eq(result2.scale, global_with_offset.scale),
            "combine(global, identity_local) scale should match global"
        );
    }

    #[test]
    fn serde_round_trip_local_transform() {
        let lt = LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 1.0),
            scale: Vec3::new(1.0, 1.0, 1.0),
        };
        let toml_str = toml::to_string(&lt).unwrap();
        let deserialized: LocalTransform3D = toml::from_str(&toml_str).unwrap();
        assert_eq!(lt, deserialized);
    }

    #[test]
    fn serde_round_trip_global_transform() {
        let gt = GlobalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::from_xyzw(0.0, 0.707, 0.0, 0.707),
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        let toml_str = toml::to_string(&gt).unwrap();
        let deserialized: GlobalTransform3D = toml::from_str(&toml_str).unwrap();
        assert_eq!(gt, deserialized);
    }
}

#[cfg(test)]
mod dirty_flag_tests {
    //! Coverage for the dirty-flag optimization and incomplete-hierarchy guard
    //! branches in `propagate_transforms_3d` / `propagate_children` that the
    //! happy-path tests above never reach.

    use acacia_core::{ComponentTypeId, Entity};
    use glam::{Quat, Vec3};
    use smallvec::SmallVec;

    use crate::change_detection::{ChangeRead, ChangeReader};
    use crate::hierarchy::{Children, Parent};
    use crate::world::World;

    use super::{GlobalTransform3D, LocalTransform3D};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn at(position: Vec3) -> LocalTransform3D {
        LocalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    fn global_transform_changed(world: &World, entity: Entity, read: ChangeRead) -> bool {
        let tid = ComponentTypeId::of::<GlobalTransform3D>();
        world
            .component_change_by_id(entity, tid, read)
            .is_some_and(|change| change.added || change.changed)
    }

    /// Parent moves while the child's `LocalTransform3D` stays clean: the
    /// `parent_changed` branch must still recompute the child.
    #[test]
    fn parent_change_forces_clean_child_update() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();
        let g0 = *world.get_component::<GlobalTransform3D>(child).unwrap();
        assert!(approx_eq(g0.position.x, 15.0));

        world.add_component(parent, at(Vec3::new(100.0, 0.0, 0.0)));
        world.propagate_transforms_3d();

        let g1 = world.get_component::<GlobalTransform3D>(child).unwrap();
        assert!(approx_eq(g1.position.x, 105.0));
    }

    #[test]
    fn reparent_and_detach_recompute_clean_local_transform() {
        let mut world = setup_world();
        let first = world.spawn();
        world.add_component(first, at(Vec3::new(10.0, 0.0, 0.0)));
        let second = world.spawn();
        world.add_component(second, at(Vec3::new(100.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.set_parent(child, first);
        world.propagate_transforms_3d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position
                .x,
            15.0
        ));

        world.set_parent(child, second);
        world.propagate_transforms_3d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position
                .x,
            105.0
        ));

        world.remove_parent(child);
        world.propagate_transforms_3d();
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform3D>(child)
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
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();
        let reader = ChangeReader::from_cursor(world.change_cursor());

        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        world.propagate_transforms_3d();
        let read = world.change_read(&reader);

        assert!(!global_transform_changed(&world, parent, read));
        assert!(!global_transform_changed(&world, child, read));
        assert!(approx_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position
                .x,
            15.0,
        ));
    }

    /// A clean subtree is pruned without rewriting its global transforms.
    #[test]
    fn clean_subtree_does_not_rewrite_global_transforms() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();
        let reader = ChangeReader::from_cursor(world.change_cursor());

        world.propagate_transforms_3d();

        let read = world.change_read(&reader);
        assert!(!global_transform_changed(&world, parent, read));
        assert!(!global_transform_changed(&world, child, read));
    }

    /// A despawned child dangling in the parent's `Children` list is skipped
    /// without panicking.
    #[test]
    fn dead_child_in_hierarchy_is_skipped() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        assert!(world.despawn(child));
        assert!(!world.is_alive(child));

        world.add_component(parent, at(Vec3::new(20.0, 0.0, 0.0)));
        world.propagate_transforms_3d();

        let pg = world.get_component::<GlobalTransform3D>(parent).unwrap();
        assert!(approx_eq(pg.position.x, 20.0));
    }

    /// A child listed in `Children` but missing its `LocalTransform3D` is
    /// skipped; the parent still propagates.
    #[test]
    fn child_without_local_transform_is_skipped() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms_3d();

        assert!(world.get_component::<GlobalTransform3D>(parent).is_some());
        assert!(world.get_component::<GlobalTransform3D>(child).is_none());
    }

    /// When a (clean) parent root has no `GlobalTransform3D` yet, a dirty child
    /// hits the missing-parent-global guard and is skipped.
    #[test]
    fn child_skipped_when_parent_global_missing() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(parent, at(Vec3::new(10.0, 0.0, 0.0)));
        let child = world.spawn();
        world.add_component(child, at(Vec3::new(5.0, 0.0, 0.0)));
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        let cursor = world.change_cursor();
        world.transform_3d_changes.advance_to(cursor);
        world.add_component(child, at(Vec3::new(7.0, 0.0, 0.0)));

        world.propagate_transforms_3d();

        assert!(world.get_component::<GlobalTransform3D>(parent).is_none());
        assert!(world.get_component::<GlobalTransform3D>(child).is_none());
    }
}
