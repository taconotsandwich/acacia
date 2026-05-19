use acacia_derive::Component;
use glam::{Affine3A, Quat, Vec3};

use acacia_core::{ComponentTypeId, Entity};

use crate::change_detection::ConsumerId;
use crate::hierarchy::{Children, Parent};
use crate::world::World;

/// Parent-relative transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct LocalTransform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl LocalTransform {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Default for LocalTransform {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct GlobalTransform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl GlobalTransform {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Default for GlobalTransform {
    fn default() -> Self {
        Self::identity()
    }
}

/// Combine a parent's world-space transform with a child's local-space transform
/// to produce the child's world-space transform.
pub(crate) fn combine(parent: &GlobalTransform, child: &LocalTransform) -> GlobalTransform {
    let parent_affine =
        Affine3A::from_scale_rotation_translation(parent.scale, parent.rotation, parent.position);
    let child_affine =
        Affine3A::from_scale_rotation_translation(child.scale, child.rotation, child.position);
    let combined = parent_affine * child_affine;
    let (scale, rotation, position) = combined.to_scale_rotation_translation();
    GlobalTransform {
        position,
        rotation,
        scale,
    }
}

impl World {
    /// Propagate LocalTransforms through the hierarchy to compute GlobalTransforms.
    ///
    /// Uses dirty-flag optimization: subtrees whose `LocalTransform` is clean
    /// and whose parent's `GlobalTransform` did not change this frame are
    /// skipped entirely.
    pub fn propagate_transforms(&mut self) {
        let local_tid = ComponentTypeId::of::<LocalTransform>();
        let parent_tid = ComponentTypeId::of::<Parent>();

        // Collect root entities: have LocalTransform, do NOT have Parent.
        let mut roots = Vec::new();
        for table in self.archetypes().tables_iter() {
            if table.has_component(local_tid) && !table.has_component(parent_tid) {
                roots.extend_from_slice(table.entities());
            }
        }

        // For each root: parent_changed = false (no parent).
        // If the root's LocalTransform is dirty, recompute GlobalTransform and
        // mark parent_changed = true for the subtree.  Otherwise skip.
        for root in roots {
            let dirty = self.is_local_transform_dirty(root);
            if dirty {
                let local = match self.get_component::<LocalTransform>(root) {
                    Some(lt) => *lt,
                    None => continue,
                };
                let global = GlobalTransform {
                    position: local.position,
                    rotation: local.rotation,
                    scale: local.scale,
                };
                // Write GlobalTransform to root. add_component handles both insert and overwrite.
                self.add_component(root, global);
            }
            // Recurse with parent_changed = dirty (if we just rewrote GlobalTransform,
            // children may need updating; otherwise only dirty children do).
            self.propagate_children(root, dirty);
        }
    }

    fn propagate_children(&mut self, entity: Entity, parent_changed: bool) {
        // Clone children list to avoid borrow conflict.
        let children = self.get_component::<Children>(entity).map(|c| c.0.clone());

        if let Some(children) = children {
            for &child in &children {
                if !self.is_alive(child) {
                    continue;
                }

                let needs_update = parent_changed || self.is_local_transform_dirty(child);

                if needs_update {
                    let child_local = match self.get_component::<LocalTransform>(child) {
                        Some(lt) => *lt,
                        None => continue,
                    };

                    // Read parent's GlobalTransform (just written above or from a
                    // previous propagation pass).
                    let parent_global = match self.get_component::<GlobalTransform>(entity) {
                        Some(gt) => *gt,
                        None => continue,
                    };

                    let child_global = combine(&parent_global, &child_local);
                    self.add_component(child, child_global);
                }

                // Recurse.  If we updated this child, its children may need
                // updating too (parent_changed = true).  If we skipped it, only
                // dirty descendants matter (parent_changed = false).
                self.propagate_children(child, needs_update);
            }
        }
    }

    /// Return `true` if the entity's `LocalTransform` has been mutated or added
    /// since the last time change bits were cleared (i.e. since last frame).
    ///
    /// Uses the broadcast consumer (id 0) which is always present.
    fn is_local_transform_dirty(&self, entity: Entity) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let local_tid = ComponentTypeId::of::<LocalTransform>();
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

    use glam::{Quat, Vec3};
    use smallvec::SmallVec;

    use crate::hierarchy::{Children, Parent};
    use crate::world::World;

    use super::{combine, GlobalTransform, LocalTransform};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform>("LocalTransform");
        world.register_component::<GlobalTransform>("GlobalTransform");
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
        world.add_component(entity, LocalTransform::identity());

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(entity)
            .expect("GlobalTransform should be present after propagation");
        assert!(vec3_approx_eq(global.position, Vec3::ZERO));
        assert!(vec3_approx_eq(global.scale, Vec3::ONE));
    }

    #[test]
    fn root_with_offset() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(entity)
            .expect("GlobalTransform should be present");
        assert!(vec3_approx_eq(global.position, Vec3::new(1.0, 2.0, 3.0)));
    }

    #[test]
    fn single_child_translation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform {
                position: Vec3::new(5.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(child)
            .expect("Child should have GlobalTransform");
        assert!(vec3_approx_eq(global.position, Vec3::new(15.0, 0.0, 0.0)));
    }

    #[test]
    fn two_level_hierarchy() {
        let mut world = setup_world();

        let grandparent = world.spawn();
        world.add_component(
            grandparent,
            LocalTransform {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform {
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
            LocalTransform {
                position: Vec3::new(3.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(child)
            .expect("Child should have GlobalTransform");
        assert!(vec3_approx_eq(global.position, Vec3::new(6.0, 0.0, 0.0)));
    }

    #[test]
    fn rotation_propagation() {
        let mut world = setup_world();

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_y(FRAC_PI_2),
                scale: Vec3::ONE,
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(child)
            .expect("Child should have GlobalTransform");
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
            LocalTransform {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform {
                position: Vec3::new(1.0, 1.0, 1.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(SmallVec::from_slice(&[child])));

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(child)
            .expect("Child should have GlobalTransform");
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
        world.add_component(entity, GlobalTransform::identity());

        world.propagate_transforms();

        let global = world
            .get_component::<GlobalTransform>(entity)
            .expect("GlobalTransform should still be present");
        assert!(vec3_approx_eq(global.position, Vec3::ZERO));
        assert!(vec3_approx_eq(global.scale, Vec3::ONE));
    }

    #[test]
    fn no_parent_treated_as_root() {
        let mut world = setup_world();

        let e1 = world.spawn();
        world.add_component(
            e1,
            LocalTransform {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let e2 = world.spawn();
        world.add_component(
            e2,
            LocalTransform {
                position: Vec3::new(0.0, 2.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        world.propagate_transforms();

        let g1 = world
            .get_component::<GlobalTransform>(e1)
            .expect("e1 should have GlobalTransform");
        let g2 = world
            .get_component::<GlobalTransform>(e2)
            .expect("e2 should have GlobalTransform");

        assert!(vec3_approx_eq(g1.position, Vec3::new(1.0, 0.0, 0.0)));
        assert!(vec3_approx_eq(g2.position, Vec3::new(0.0, 2.0, 0.0)));
    }

    #[test]
    fn multiple_independent_roots() {
        let mut world = setup_world();

        let root_a = world.spawn();
        world.add_component(
            root_a,
            LocalTransform {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child_a = world.spawn();
        world.add_component(
            child_a,
            LocalTransform {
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
            LocalTransform {
                position: Vec3::new(0.0, 20.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let child_b = world.spawn();
        world.add_component(
            child_b,
            LocalTransform {
                position: Vec3::new(0.0, 5.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child_b, Parent(root_b));
        world.add_component(root_b, Children(SmallVec::from_slice(&[child_b])));

        world.propagate_transforms();

        let ga = world
            .get_component::<GlobalTransform>(child_a)
            .expect("child_a should have GlobalTransform");
        let gb = world
            .get_component::<GlobalTransform>(child_b)
            .expect("child_b should have GlobalTransform");

        assert!(vec3_approx_eq(ga.position, Vec3::new(11.0, 0.0, 0.0)));
        assert!(vec3_approx_eq(gb.position, Vec3::new(0.0, 25.0, 0.0)));
    }

    #[test]
    fn combine_identity_is_noop() {
        let identity_global = GlobalTransform::identity();
        let identity_local = LocalTransform::identity();

        let local_with_offset = LocalTransform {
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

        let global_with_offset = GlobalTransform {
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
        let lt = LocalTransform {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 1.0),
            scale: Vec3::new(1.0, 1.0, 1.0),
        };
        let toml_str = toml::to_string(&lt).unwrap();
        let deserialized: LocalTransform = toml::from_str(&toml_str).unwrap();
        assert_eq!(lt, deserialized);
    }

    #[test]
    fn serde_round_trip_global_transform() {
        let gt = GlobalTransform {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::from_xyzw(0.0, 0.707, 0.0, 0.707),
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        let toml_str = toml::to_string(&gt).unwrap();
        let deserialized: GlobalTransform = toml::from_str(&toml_str).unwrap();
        assert_eq!(gt, deserialized);
    }
}
