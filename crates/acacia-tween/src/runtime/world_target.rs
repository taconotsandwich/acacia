use acacia_core::Entity;
use acacia_core::engine::ToGlam;
#[cfg(feature = "dimension-2d")]
use acacia_core::engine::ToScript;
use acacia_ecs::{World, hierarchy::Parent};

use super::target::ResolvedTarget;
use crate::{target::TransformProperty, value_ops};
use acacia_value::Value;

impl ResolvedTarget {
    fn ancestor_path(&self, world: &World, entity: Entity) -> Option<std::sync::MutexGuard<'_, Vec<Entity>>> {
        let mut path = self.ancestors.as_ref()?.lock().unwrap_or_else(|p| p.into_inner());
        path.clear();
        let mut next = Some(entity);
        while let Some(current) = next {
            measure_count!(ancestor_visits);
            // A valid ancestry cannot visit more nodes than exist. This also
            // catches malformed cycles without allocating a set each read.
            if path.len() >= world.alive_count() as usize || !world.is_alive(current) {
                return None;
            }
            path.push(current);
            next = world.get_component::<Parent>(current).map(|p| p.0);
        }
        Some(path)
    }

    #[cfg(feature = "dimension-3d")]
    fn global_3d(&self, world: &World, entity: Entity) -> Option<acacia_ecs::transform3d::WorldTransform3D> {
        use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
        let path = self.ancestor_path(world, entity)?;
        let mut global: Option<WorldTransform3D> = None;
        for &current in path.iter().rev() {
            let local = world.get_component::<Transform3D>(current)?;
            global = Some(match global {
                Some(parent) => parent.combined_with_local(&local),
                None => local.to_world(),
            });
        }
        global
    }

    #[cfg(feature = "dimension-2d")]
    fn global_2d(&self, world: &World, entity: Entity) -> Option<acacia_ecs::transform2d::WorldTransform2D> {
        use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
        let path = self.ancestor_path(world, entity)?;
        let mut global: Option<WorldTransform2D> = None;
        for &current in path.iter().rev() {
            let local = world.get_component::<Transform2D>(current)?;
            global = Some(match global {
                Some(parent) => parent.combined_with_local(&local),
                None => local.to_world(),
            });
        }
        global
    }

    pub(super) fn read_world(&self, world: &World, entity: Entity, property: TransformProperty) -> Option<Value> {
        use TransformProperty::*;
        match property {
            #[cfg(feature = "dimension-3d")]
            WorldPosition3D | WorldRotation3D | WorldScale3D => {
                let global = self.global_3d(world, entity)?;
                Some(match property {
                    WorldPosition3D => Value::Vec3(global.position()),
                    WorldRotation3D => Value::Quat(global.rotation()),
                    _ => Value::Vec3(global.scale()),
                })
            }
            #[cfg(feature = "dimension-2d")]
            WorldPosition2D | WorldRotation2D | WorldScale2D => {
                let global = self.global_2d(world, entity)?;
                Some(match property {
                    WorldPosition2D => Value::Vec2(global.position()),
                    WorldRotation2D => Value::from_f32(global.rotation()),
                    _ => Value::Vec2(global.scale()),
                })
            }
            _ => None,
        }
    }

    pub(super) fn write_world(
        &self,
        world: &mut World,
        entity: Entity,
        property: TransformProperty,
        value: Value,
    ) -> Option<()> {
        use TransformProperty::*;
        let parent = world.get_component::<Parent>(entity).map(|p| p.0);
        match property {
            #[cfg(feature = "dimension-3d")]
            WorldPosition3D | WorldRotation3D | WorldScale3D => {
                use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
                let parent = match parent {
                    Some(p) => self.global_3d(world, p)?,
                    None => WorldTransform3D::identity(),
                };
                // A singular parent has no unambiguous world-to-local mapping.
                if !parent.scale().is_finite() || parent.scale().to_glam().cmpeq(glam::Vec3::ZERO).any() {
                    return None;
                }
                let value = value_ops::validated(match (property, value) {
                    (WorldPosition3D, Value::Vec3(v)) => Value::Vec3(
                        (v - parent.position()).transform_by_quaternion(parent.rotation().inverse()) / parent.scale(),
                    ),
                    (WorldRotation3D, Value::Quat(v)) => Value::Quat(parent.rotation().inverse() * v),
                    (WorldScale3D, Value::Vec3(v)) => Value::Vec3(v / parent.scale()),
                    _ => return None,
                })?;
                let mut local = world.get_component_mut::<Transform3D>(entity)?;
                match (property, value) {
                    (WorldPosition3D, Value::Vec3(v)) => local.set_local_position(v),
                    (WorldRotation3D, Value::Quat(v)) => local.set_local_rotation(v),
                    (WorldScale3D, Value::Vec3(v)) => local.set_local_scale(v),
                    _ => return None,
                }
            }
            #[cfg(feature = "dimension-2d")]
            WorldPosition2D | WorldRotation2D | WorldScale2D => {
                use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
                let parent = match parent {
                    Some(p) => self.global_2d(world, p)?,
                    None => WorldTransform2D::identity(),
                };
                if !parent.scale().is_finite() || parent.scale().to_glam().cmpeq(glam::Vec2::ZERO).any() {
                    return None;
                }
                let value = value_ops::validated(match (property, value) {
                    (WorldPosition2D, Value::Vec2(v)) => Value::Vec2(
                        (glam::Mat2::from_angle(-parent.rotation()) * (v - parent.position()).to_glam()).to_script()
                            / parent.scale(),
                    ),
                    (WorldRotation2D, Value::Float(v)) => Value::from_f32(v as f32 - parent.rotation()),
                    (WorldScale2D, Value::Vec2(v)) => Value::Vec2(v / parent.scale()),
                    _ => return None,
                })?;
                let mut local = world.get_component_mut::<Transform2D>(entity)?;
                match (property, value) {
                    (WorldPosition2D, Value::Vec2(v)) => local.set_local_position(v),
                    (WorldRotation2D, Value::Float(v)) => local.set_local_rotation(v as f32),
                    (WorldScale2D, Value::Vec2(v)) => local.set_local_scale(v),
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(())
    }
}
