#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::target::TransformProperty;
use acacia_core::{ComponentTypeId, Entity};
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;

use crate::{
    lifecycle::TweenOutcome,
    target::TargetBinding,
    value::{TweenValue, TweenValueKind},
};

#[derive(Debug)]
pub(crate) struct ResolvedTarget {
    pub binding: TargetBinding,
    pub kind: TweenValueKind,
    source: Option<Box<ResolvedTarget>>,
    field: Option<std::sync::Arc<crate::typed_binding::RegisteredField>>,
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub ancestors: std::sync::Mutex<Vec<Entity>>,
}

impl ResolvedTarget {
    pub fn new(
        world: &World,
        binding: TargetBinding,
        kind: TweenValueKind,
    ) -> Result<Self, crate::TweenError> {
        let source = if let TargetBinding::Channels {
            source,
            source_kind,
            mask,
        } = &binding
        {
            let full = match source_kind {
                TweenValueKind::Vector2 => 3,
                TweenValueKind::Vector3 => 7,
                _ => 0,
            };
            if kind != TweenValueKind::Scalar
                || full == 0
                || *mask == 0
                || mask & !full != 0
                || !mask.is_power_of_two() && *mask != full
                || matches!(**source, TargetBinding::Channels { .. })
            {
                return Err(crate::TweenError::TypeMismatch);
            }
            Some(Box::new(Self::new(
                world,
                (**source).clone(),
                *source_kind,
            )?))
        } else {
            None
        };
        let field = if let TargetBinding::Component {
            component,
            field_path,
            ..
        } = &binding
        {
            Some(crate::typed_binding::resolve(
                world, *component, field_path, kind,
            )?)
        } else {
            None
        };
        Ok(Self {
            binding,
            kind,
            source,
            field,
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            ancestors: std::sync::Mutex::new(Vec::new()),
        })
    }

    pub(super) fn restoration_target(&self, world: &World) -> Result<Self, crate::TweenError> {
        use crate::target::TransformProperty::*;
        if let TargetBinding::Channels { mask, .. } = &self.binding {
            if self.is_world() || mask.count_ones() > 1 {
                return self
                    .source
                    .as_ref()
                    .expect("resolved source")
                    .restoration_target(world);
            }
        }
        let binding = match self.binding {
            TargetBinding::Transform { entity, property } => TargetBinding::Transform {
                entity,
                property: match property {
                    WorldPosition2D => LocalPosition2D,
                    WorldPosition3D => LocalPosition3D,
                    WorldRotation2D => LocalRotation2D,
                    WorldRotation3D => LocalRotation3D,
                    WorldScale2D => LocalScale2D,
                    WorldScale3D => LocalScale3D,
                    local => local,
                },
            },
            _ => self.binding.clone(),
        };
        Self::new(world, binding, self.kind)
    }

    pub(super) fn is_world(&self) -> bool {
        self.source.as_ref().is_some_and(|source| source.is_world())
            || matches!(self.binding, TargetBinding::Transform { property, .. } if (property as u8) >= 6)
    }

    pub(super) fn hierarchy_depth(&self, world: &World) -> Result<u32, TweenOutcome> {
        let mut depth = 0;
        let mut entity = self.entity();
        while let Some(parent) = world.get_component::<acacia_ecs::hierarchy::Parent>(entity) {
            entity = parent.0;
            depth += 1;
            if depth > world.alive_count() || !world.is_alive(entity) {
                return Err(TweenOutcome::BindingInvalidated);
            }
        }
        Ok(depth)
    }

    pub fn entity(&self) -> Entity {
        match &self.binding {
            TargetBinding::Transform { entity, .. }
            | TargetBinding::Field { entity, .. }
            | TargetBinding::Component { entity, .. } => *entity,
            TargetBinding::Named(_) => Entity::PLACEHOLDER,
            TargetBinding::Channels { .. } => self
                .source
                .as_ref()
                .map_or(Entity::PLACEHOLDER, |s| s.entity()),
        }
    }

    pub fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        if !world.is_alive(self.entity()) {
            return Err(TweenOutcome::TargetDestroyed);
        }
        self.read_value(world)
            .and_then(TweenValue::validated)
            .filter(|value| value.kind() == self.kind)
            .ok_or(TweenOutcome::BindingInvalidated)
    }

    fn read_value(&self, world: &World) -> Option<TweenValue> {
        match &self.binding {
            TargetBinding::Component { entity, .. } => self.field.as_ref()?.read(world, *entity),
            TargetBinding::Channels { mask, .. } => Some(TweenValue::F32(
                self.source.as_ref()?.read(world).ok()?.components()
                    [mask.trailing_zeros() as usize],
            )),
            TargetBinding::Field {
                entity,
                component,
                byte_offset,
            } => {
                let bytes = world.get_component_bytes_by_id(*entity, *component)?;
                let start = *byte_offset as usize;
                let mut components = [0.0; 4];
                for (part, bytes) in components.iter_mut().zip(
                    bytes
                        .get(start..start.checked_add(self.byte_count())?)?
                        .as_chunks::<4>()
                        .0,
                ) {
                    *part = f32::from_ne_bytes(*bytes);
                }
                TweenValue::from_components(self.kind as u8, components)
            }
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            TargetBinding::Transform { entity, property } => match property {
                #[cfg(feature = "dimension-2d")]
                TransformProperty::LocalPosition2D => Some(TweenValue::Vec2(
                    world.get_component::<LocalTransform2D>(*entity)?.position,
                )),
                #[cfg(feature = "dimension-2d")]
                TransformProperty::LocalRotation2D => Some(TweenValue::F32(
                    world.get_component::<LocalTransform2D>(*entity)?.rotation,
                )),
                #[cfg(feature = "dimension-2d")]
                TransformProperty::LocalScale2D => Some(TweenValue::Vec2(
                    world.get_component::<LocalTransform2D>(*entity)?.scale,
                )),
                #[cfg(feature = "dimension-3d")]
                TransformProperty::LocalPosition3D => Some(TweenValue::Vec3(
                    world.get_component::<LocalTransform3D>(*entity)?.position,
                )),
                #[cfg(feature = "dimension-3d")]
                TransformProperty::LocalRotation3D => Some(TweenValue::Quat(
                    world.get_component::<LocalTransform3D>(*entity)?.rotation,
                )),
                #[cfg(feature = "dimension-3d")]
                TransformProperty::LocalScale3D => Some(TweenValue::Vec3(
                    world.get_component::<LocalTransform3D>(*entity)?.scale,
                )),
                #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
                _ => self.read_world(world, *entity, *property),
                #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
                _ => None,
            },
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => None,
            TargetBinding::Named(_) => None,
        }
    }

    pub fn write(&self, world: &mut World, value: TweenValue) -> Result<(), TweenOutcome> {
        if !world.is_alive(self.entity()) {
            return Err(TweenOutcome::TargetDestroyed);
        }
        if value.kind() != self.kind || self.write_value(world, value).is_none() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        Ok(())
    }

    fn write_value(&self, world: &mut World, value: TweenValue) -> Option<()> {
        match &self.binding {
            TargetBinding::Component { entity, .. } => {
                return self.field.as_ref()?.write(world, *entity, value);
            }
            TargetBinding::Channels { mask, .. } => {
                let TweenValue::F32(value) = value else {
                    return None;
                };
                let source = self.source.as_ref()?;
                let mut parts = source.read(world).ok()?.components();
                for (index, part) in parts.iter_mut().enumerate() {
                    if mask & (1 << index) != 0 {
                        *part = value;
                    }
                }
                source
                    .write(
                        world,
                        TweenValue::from_components(source.kind as u8, parts)?,
                    )
                    .ok()?;
            }
            TargetBinding::Field {
                entity,
                component,
                byte_offset,
            } => {
                let bytes = world.get_component_bytes_mut_by_id(*entity, *component)?;
                let start = *byte_offset as usize;
                for (bytes, part) in bytes
                    .get_mut(start..start.checked_add(self.byte_count())?)?
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(value.components())
                {
                    bytes.copy_from_slice(&part.to_ne_bytes());
                }
            }
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            TargetBinding::Transform { entity, property } => match (*property, value) {
                #[cfg(feature = "dimension-2d")]
                (TransformProperty::LocalPosition2D, TweenValue::Vec2(v)) => {
                    world
                        .get_component_mut::<LocalTransform2D>(*entity)?
                        .position = v
                }
                #[cfg(feature = "dimension-2d")]
                (TransformProperty::LocalRotation2D, TweenValue::F32(v)) => {
                    world
                        .get_component_mut::<LocalTransform2D>(*entity)?
                        .rotation = v
                }
                #[cfg(feature = "dimension-2d")]
                (TransformProperty::LocalScale2D, TweenValue::Vec2(v)) => {
                    world.get_component_mut::<LocalTransform2D>(*entity)?.scale = v
                }
                #[cfg(feature = "dimension-3d")]
                (TransformProperty::LocalPosition3D, TweenValue::Vec3(v)) => {
                    world
                        .get_component_mut::<LocalTransform3D>(*entity)?
                        .position = v
                }
                #[cfg(feature = "dimension-3d")]
                (TransformProperty::LocalRotation3D, TweenValue::Quat(v)) => {
                    world
                        .get_component_mut::<LocalTransform3D>(*entity)?
                        .rotation = v
                }
                #[cfg(feature = "dimension-3d")]
                (TransformProperty::LocalScale3D, TweenValue::Vec3(v)) => {
                    world.get_component_mut::<LocalTransform3D>(*entity)?.scale = v
                }
                #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
                _ => return self.write_world(world, *entity, *property, value),
                #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
                _ => return None,
            },
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => return None,
            TargetBinding::Named(_) => return None,
        }
        Some(())
    }

    fn byte_count(&self) -> usize {
        self.kind.byte_count()
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        if self.entity() != other.entity() {
            return false;
        }
        if let (
            TargetBinding::Channels {
                source: a,
                mask: a_mask,
                ..
            },
            TargetBinding::Channels {
                source: b,
                mask: b_mask,
                ..
            },
        ) = (&self.binding, &other.binding)
        {
            if a == b {
                return a_mask & b_mask != 0;
            }
        }
        match (self.physical_range(), other.physical_range()) {
            (Some((a, a_start, a_len)), Some((b, b_start, b_len))) => {
                a == b && a_start < b_start + b_len && b_start < a_start + a_len
            }
            _ => false,
        }
    }

    fn physical_range(&self) -> Option<(ComponentTypeId, u64, u64)> {
        match &self.binding {
            TargetBinding::Component { component, .. } => Some((
                *component,
                self.field.as_ref()?.byte_offset.into(),
                self.byte_count() as u64,
            )),
            TargetBinding::Channels { mask, .. } => {
                let source = self.source.as_ref()?;
                let (component, start, length) = source.physical_range()?;
                // Parent rotation can make one world position axis touch several
                // local coordinates. Preserve that ownership against local writers.
                if matches!(
                    source.binding,
                    TargetBinding::Transform {
                        property: crate::target::TransformProperty::WorldPosition2D
                            | crate::target::TransformProperty::WorldPosition3D,
                        ..
                    }
                ) {
                    Some((component, start, length))
                } else {
                    Some((
                        component,
                        start + u64::from(mask.trailing_zeros()) * 4,
                        u64::from(mask.count_ones()) * 4,
                    ))
                }
            }
            TargetBinding::Field {
                component,
                byte_offset,
                ..
            } => Some((
                *component,
                u64::from(*byte_offset),
                self.byte_count() as u64,
            )),
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            TargetBinding::Transform { property, .. } => {
                use TransformProperty::*;
                let (component, offset, bytes) = match property {
                    #[cfg(feature = "dimension-2d")]
                    LocalPosition2D | WorldPosition2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, position),
                        8,
                    ),
                    #[cfg(feature = "dimension-2d")]
                    LocalRotation2D | WorldRotation2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, rotation),
                        4,
                    ),
                    #[cfg(feature = "dimension-2d")]
                    LocalScale2D | WorldScale2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, scale),
                        8,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalPosition3D | WorldPosition3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, position),
                        12,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalRotation3D | WorldRotation3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, rotation),
                        16,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalScale3D | WorldScale3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, scale),
                        12,
                    ),
                    #[cfg(not(all(feature = "dimension-2d", feature = "dimension-3d")))]
                    _ => return None,
                };
                Some((component, offset as u64, bytes))
            }
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => None,
            TargetBinding::Named(_) => None,
        }
    }
}
