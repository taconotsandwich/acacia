use acacia_core::Entity;
use acacia_ecs::{World, hierarchy::Parent};

use super::target::ResolvedTarget;
use crate::{target::TransformProperty, value::TweenValue};

impl ResolvedTarget {
    fn ancestor_path(
        &self,
        world: &World,
        entity: Entity,
    ) -> Option<std::sync::MutexGuard<'_, Vec<Entity>>> {
        let mut path = self
            .ancestors
            .as_ref()?
            .lock()
            .unwrap_or_else(|p| p.into_inner());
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
    fn global_3d(
        &self,
        world: &World,
        entity: Entity,
    ) -> Option<acacia_ecs::transform3d::GlobalTransform3D> {
        use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
        let path = self.ancestor_path(world, entity)?;
        let mut global: Option<GlobalTransform3D> = None;
        for &current in path.iter().rev() {
            let local = world.get_component::<LocalTransform3D>(current)?;
            global = Some(match global {
                Some(parent) => parent.combined_with_local(&local),
                None => local.to_global(),
            });
        }
        global
    }

    #[cfg(feature = "dimension-2d")]
    fn global_2d(
        &self,
        world: &World,
        entity: Entity,
    ) -> Option<acacia_ecs::transform2d::GlobalTransform2D> {
        use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
        let path = self.ancestor_path(world, entity)?;
        let mut global: Option<GlobalTransform2D> = None;
        for &current in path.iter().rev() {
            let local = world.get_component::<LocalTransform2D>(current)?;
            global = Some(match global {
                Some(parent) => parent.combined_with_local(&local),
                None => local.to_global(),
            });
        }
        global
    }

    pub(super) fn read_world(
        &self,
        world: &World,
        entity: Entity,
        property: TransformProperty,
    ) -> Option<TweenValue> {
        use TransformProperty::*;
        match property {
            #[cfg(feature = "dimension-3d")]
            WorldPosition3D | WorldRotation3D | WorldScale3D => {
                let global = self.global_3d(world, entity)?;
                Some(match property {
                    WorldPosition3D => TweenValue::Vec3(global.position),
                    WorldRotation3D => TweenValue::Quat(global.rotation),
                    _ => TweenValue::Vec3(global.scale),
                })
            }
            #[cfg(feature = "dimension-2d")]
            WorldPosition2D | WorldRotation2D | WorldScale2D => {
                let global = self.global_2d(world, entity)?;
                Some(match property {
                    WorldPosition2D => TweenValue::Vec2(global.position),
                    WorldRotation2D => TweenValue::F32(global.rotation),
                    _ => TweenValue::Vec2(global.scale),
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
        value: TweenValue,
    ) -> Option<()> {
        use TransformProperty::*;
        let parent = world.get_component::<Parent>(entity).map(|p| p.0);
        match property {
            #[cfg(feature = "dimension-3d")]
            WorldPosition3D | WorldRotation3D | WorldScale3D => {
                use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
                let parent = match parent {
                    Some(p) => self.global_3d(world, p)?,
                    None => GlobalTransform3D::identity(),
                };
                // A singular parent has no unambiguous world-to-local mapping.
                if !parent.scale.is_finite() || parent.scale.cmpeq(glam::Vec3::ZERO).any() {
                    return None;
                }
                let value = match (property, value) {
                    (WorldPosition3D, TweenValue::Vec3(v)) => TweenValue::Vec3(
                        (parent.rotation.inverse() * (v - parent.position)) / parent.scale,
                    ),
                    (WorldRotation3D, TweenValue::Quat(v)) => {
                        TweenValue::Quat(parent.rotation.inverse() * v)
                    }
                    (WorldScale3D, TweenValue::Vec3(v)) => TweenValue::Vec3(v / parent.scale),
                    _ => return None,
                }
                .validated()?;
                let local = world.get_component_mut::<LocalTransform3D>(entity)?;
                match (property, value) {
                    (WorldPosition3D, TweenValue::Vec3(v)) => local.position = v,
                    (WorldRotation3D, TweenValue::Quat(v)) => local.rotation = v,
                    (WorldScale3D, TweenValue::Vec3(v)) => local.scale = v,
                    _ => return None,
                }
            }
            #[cfg(feature = "dimension-2d")]
            WorldPosition2D | WorldRotation2D | WorldScale2D => {
                use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
                let parent = match parent {
                    Some(p) => self.global_2d(world, p)?,
                    None => GlobalTransform2D::identity(),
                };
                if !parent.scale.is_finite() || parent.scale.cmpeq(glam::Vec2::ZERO).any() {
                    return None;
                }
                let value = match (property, value) {
                    (WorldPosition2D, TweenValue::Vec2(v)) => TweenValue::Vec2(
                        glam::Mat2::from_angle(-parent.rotation) * (v - parent.position)
                            / parent.scale,
                    ),
                    (WorldRotation2D, TweenValue::F32(v)) => TweenValue::F32(v - parent.rotation),
                    (WorldScale2D, TweenValue::Vec2(v)) => TweenValue::Vec2(v / parent.scale),
                    _ => return None,
                }
                .validated()?;
                let local = world.get_component_mut::<LocalTransform2D>(entity)?;
                match (property, value) {
                    (WorldPosition2D, TweenValue::Vec2(v)) => local.position = v,
                    (WorldRotation2D, TweenValue::F32(v)) => local.rotation = v,
                    (WorldScale2D, TweenValue::Vec2(v)) => local.scale = v,
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(())
    }
}
