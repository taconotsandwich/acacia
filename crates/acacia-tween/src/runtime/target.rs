#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::target::TransformProperty;
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use std::sync::atomic::AtomicU32;

use crate::{
    lifecycle::TweenOutcome,
    target::TargetBinding,
    value::{TweenValue, TweenValueKind},
};

mod ownership;

/// Apart so that the checks that call these inline down to the binding at hand. A
/// target with a source is rare, and its source may have a source of its own.
fn source_is_world(source: &ResolvedTarget) -> bool {
    source.is_world()
}

fn source_is_guarded(source: &ResolvedTarget) -> bool {
    source.is_guarded_by_structure()
}

#[derive(Debug)]
pub(crate) struct ResolvedTarget {
    pub binding: TargetBinding,
    pub kind: TweenValueKind,
    access: TargetAccess,
    /// Scratch for walking a world-space target's parents. Only those allocate it.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub ancestors: Option<Box<std::sync::Mutex<Vec<Entity>>>>,
}

/// Whether this 3D local transform property holds a usable value of this kind,
/// read without the component's lock. False only means a full check must decide.
#[inline]
pub(super) fn local_transform_passes(
    world: &mut World,
    entity: Entity,
    property: crate::target::TransformProperty,
    kind: TweenValueKind,
) -> bool {
    #[cfg(feature = "dimension-3d")]
    {
        use crate::target::TransformProperty::{LocalPosition3D, LocalRotation3D, LocalScale3D};
        let wanted = match property {
            LocalPosition3D | LocalScale3D => TweenValueKind::Vector3,
            LocalRotation3D => TweenValueKind::Quaternion,
            _ => return false,
        };
        if kind != wanted {
            return false;
        }
        let Some(transform) = world.read_component::<LocalTransform3D>(entity) else {
            return false;
        };
        match property {
            LocalPosition3D => transform.position.is_finite(),
            LocalScale3D => transform.scale.is_finite(),
            _ => transform.rotation.is_finite() && transform.rotation.length_squared() > 0.,
        }
    }
    #[cfg(not(feature = "dimension-3d"))]
    {
        let _ = (world, entity, property, kind);
        false
    }
}

impl ResolvedTarget {
    /// Inlined so a plain transform reaches its node part by part rather than
    /// being read back whole out of a returned `Result`.
    #[inline(always)]
    pub fn new(
        world: &World,
        binding: TargetBinding,
        kind: TweenValueKind,
    ) -> Result<Self, crate::TweenError> {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        if matches!(binding, TargetBinding::Transform { property, .. } if property.is_local()) {
            return Ok(Self {
                binding,
                kind,
                access: TargetAccess::Direct,
                ancestors: None,
            });
        }
        Self::resolve(world, binding, kind)
    }

    fn resolve(
        world: &World,
        binding: TargetBinding,
        kind: TweenValueKind,
    ) -> Result<Self, crate::TweenError> {
        let access = match &binding {
            TargetBinding::Output(output) => {
                if output.state.read().kind() != kind {
                    return Err(crate::TweenError::TypeMismatch);
                }
                TargetAccess::Output(AtomicU32::new(u32::MAX))
            }
            TargetBinding::Channels {
                source,
                source_kind,
                mask,
            } => {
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
                TargetAccess::Source(Box::new(Self::new(
                    world,
                    (**source).clone(),
                    *source_kind,
                )?))
            }
            TargetBinding::Component {
                component,
                field_path,
                ..
            } => TargetAccess::Field(crate::typed_binding::resolve(
                world, *component, field_path, kind,
            )?),
            TargetBinding::Field {
                component,
                byte_offset,
                ..
            } => TargetAccess::Field(crate::typed_binding::resolve_offset(
                world,
                *component,
                *byte_offset,
                kind,
            )?),
            TargetBinding::Adapter(target) => {
                TargetAccess::Adapter(Box::new(crate::adapters::ResolvedAdapter::new(
                    world,
                    target,
                    if kind == TweenValueKind::Color {
                        TweenValueKind::Vector4
                    } else {
                        kind
                    },
                )?))
            }
            _ => TargetAccess::Direct,
        };
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let ancestors =
            matches!(binding, TargetBinding::Transform { property, .. } if !property.is_local())
                .then(Box::default);
        Ok(Self {
            binding,
            kind,
            access,
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            ancestors,
        })
    }

    /// Whether `prepare` has anything to do.
    #[inline(always)]
    pub(super) fn needs_preparing(&self) -> bool {
        matches!(
            self.access,
            TargetAccess::Source(_) | TargetAccess::Adapter(_)
        )
    }

    #[inline(always)]
    pub(super) fn prepare(&mut self, world: &mut World) -> Result<(), crate::TweenError> {
        match &mut self.access {
            TargetAccess::Source(source) => source.prepare(world),
            TargetAccess::Adapter(adapter) => adapter.prepare(world),
            _ => Ok(()),
        }
    }

    pub(super) fn capture_restoration(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        if let Some(adapter) = self.adapter() {
            adapter.capture_restoration(world);
        }
        self.read(world)
    }

    #[inline(always)]
    pub(super) fn output(&self) -> Option<&crate::output::OutputTarget> {
        if let TargetBinding::Output(output) = &self.binding {
            Some(output)
        } else {
            self.source().and_then(|source| source.output())
        }
    }
    fn source(&self) -> Option<&ResolvedTarget> {
        if let TargetAccess::Source(source) = &self.access {
            Some(source)
        } else {
            None
        }
    }
    fn field(&self) -> Option<&crate::typed_binding::RegisteredField> {
        if let TargetAccess::Field(field) = &self.access {
            Some(field)
        } else {
            None
        }
    }
    pub(super) fn has_adapter(&self) -> bool {
        self.adapter().is_some() || self.source().is_some_and(|s| s.has_adapter())
    }

    fn adapter(&self) -> Option<&crate::adapters::ResolvedAdapter> {
        if let TargetAccess::Adapter(adapter) = &self.access {
            Some(adapter)
        } else {
            None
        }
    }

    pub(super) fn restoration_target(&self, world: &World) -> Result<Self, crate::TweenError> {
        use crate::target::TransformProperty::*;
        if let TargetBinding::Channels { mask, .. } = &self.binding {
            if self.is_world()
                || mask.count_ones() > 1
                || self.source().is_some_and(|s| s.adapter().is_some())
            {
                return self
                    .source()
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
        let mut target = Self::new(world, binding, self.kind)?;
        if let TargetAccess::Adapter(adapter) = &mut target.access {
            adapter.restore_physical_field(world);
        }
        Ok(target)
    }

    #[inline(always)]
    pub(super) fn is_world(&self) -> bool {
        if let TargetAccess::Source(source) = &self.access {
            return source_is_world(source);
        }
        matches!(self.binding, TargetBinding::Transform { property, .. } if (property as u8) >= 6)
    }

    /// Whether only a structural change (spawn, despawn, or component add or
    /// remove) can invalidate this target, as long as no writer can break its
    /// value (see [`Self::is_value_sensitive`]). Tween writes stay finite, so
    /// values hold. Adapters and world-space paths read state the structural
    /// epoch does not cover. An output's value is only ever a validated sample,
    /// and no world state can invalidate it.
    #[inline(always)]
    pub(super) fn is_guarded_by_structure(&self) -> bool {
        if let TargetAccess::Source(source) = &self.access {
            return source_is_guarded(source);
        }
        if matches!(self.binding, TargetBinding::Output(_)) {
            return true;
        }
        !self.is_world()
            && self.adapter().is_none()
            && matches!(
                self.binding,
                TargetBinding::Transform { .. }
                    | TargetBinding::Field { .. }
                    | TargetBinding::Component { .. }
            )
    }

    /// Whether this value has an invariant beyond being finite, which a tween
    /// writing only part of it can break: a rotation's length, a color's range.
    #[inline(always)]
    pub(super) fn is_value_sensitive(&self) -> bool {
        matches!(
            self.kind,
            TweenValueKind::Quaternion | TweenValueKind::Color
        )
    }

    /// Whether this target writes a named field, which may be part of another
    /// target's value.
    #[inline(always)]
    pub(super) fn writes_a_field(&self) -> bool {
        matches!(
            self.binding,
            TargetBinding::Field { .. } | TargetBinding::Component { .. }
        )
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
            TargetBinding::Named(_) | TargetBinding::Output(_) => Entity::PLACEHOLDER,
            TargetBinding::Adapter(_) => self
                .adapter()
                .map_or(Entity::PLACEHOLDER, |adapter| adapter.entity()),
            TargetBinding::Channels { .. } => {
                self.source().map_or(Entity::PLACEHOLDER, |s| s.entity())
            }
        }
    }

    pub(super) fn validate(&self, world: &World) -> Result<(), TweenOutcome> {
        if let Some(source) = self.source() {
            return source.validate(world);
        }
        if let Some(adapter) = self.adapter() {
            if self.kind == TweenValueKind::Color {
                return self.read(world).map(|_| ());
            }
            return adapter.validate(world);
        }
        self.read(world).map(|_| ())
    }

    /// `validate` for a caller holding the world exclusively, which lets a plain
    /// local transform pass without the component's lock. Any other target, and
    /// any value this rejects, gets the full check and its specific error.
    #[inline]
    pub(super) fn validate_exclusive(&self, world: &mut World) -> Result<(), TweenOutcome> {
        if let TargetBinding::Transform { entity, property } = self.binding {
            if local_transform_passes(world, entity, property, self.kind) {
                return Ok(());
            }
        }
        self.validate(world)
    }

    /// A local transform target, which needs nothing resolved from the world.
    #[inline(always)]
    pub(super) fn local_transform(
        entity: Entity,
        property: crate::target::TransformProperty,
        kind: TweenValueKind,
    ) -> Self {
        Self {
            binding: TargetBinding::Transform { entity, property },
            kind,
            access: TargetAccess::Direct,
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            ancestors: None,
        }
    }

    pub fn read(&self, world: &World) -> Result<TweenValue, TweenOutcome> {
        let value = if let TargetBinding::Output(output) = &self.binding {
            Some(output.state.read())
        } else if let Some(adapter) = self.adapter() {
            let value = adapter.read(world)?;
            if self.kind == TweenValueKind::Color {
                TweenValue::from_components(self.kind as u8, value.components())
            } else {
                Some(value)
            }
        } else if let TargetBinding::Channels { mask, .. } = self.binding {
            Some(TweenValue::F32(
                self.source()
                    .expect("resolved source")
                    .read(world)?
                    .components()[mask.trailing_zeros() as usize],
            ))
        } else {
            if !world.is_alive(self.entity()) {
                return Err(TweenOutcome::TargetDestroyed);
            }
            self.read_value(world)
        };
        value
            .and_then(TweenValue::validated)
            .filter(|value| value.kind() == self.kind)
            .ok_or(TweenOutcome::BindingInvalidated)
    }

    pub fn accepts(&self, value: TweenValue) -> bool {
        value.kind() == self.kind
            && self
                .adapter()
                .is_none_or(|adapter| adapter.accepts(value.adapter_value()))
    }

    fn read_value(&self, world: &World) -> Option<TweenValue> {
        match &self.binding {
            TargetBinding::Component { entity, .. } => self.field()?.read(world, *entity),
            TargetBinding::Field { entity, .. } => self.field()?.read(world, *entity),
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
            TargetBinding::Named(_)
            | TargetBinding::Output(_)
            | TargetBinding::Adapter(_)
            | TargetBinding::Channels { .. } => None,
        }
    }

    /// Takes a reference because a value freshly written field by field stalls
    /// the CPU if copied whole, and a tick does this once per tween. `owner` is the
    /// root writing, which an output's delivery names.
    #[inline(always)]
    pub fn write(
        &self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
        owner: crate::TweenId,
        value: &TweenValue,
    ) -> Result<(), TweenOutcome> {
        measure_stage!(Writes);
        measure_count!(writes);
        if value.kind() != self.kind {
            return Err(TweenOutcome::BindingInvalidated);
        }
        if let (TargetBinding::Output(output), TargetAccess::Output(hint)) =
            (&self.binding, &self.access)
        {
            return outputs.write(output, hint, value, owner);
        }
        self.write_to_world(world, outputs, owner, value)
    }

    fn write_to_world(
        &self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
        owner: crate::TweenId,
        value: &TweenValue,
    ) -> Result<(), TweenOutcome> {
        if let Some(adapter) = self.adapter() {
            return adapter.write(world, value.saturated().adapter_value());
        }
        if let TargetBinding::Channels { mask, .. } = self.binding {
            let &TweenValue::F32(value) = value else {
                return Err(TweenOutcome::BindingInvalidated);
            };
            let source = self.source().expect("resolved source");
            let mut parts = source.read(world)?.components();
            for (index, part) in parts.iter_mut().enumerate() {
                if mask & (1 << index) != 0 {
                    *part = value;
                }
            }
            return source.write(
                world,
                outputs,
                owner,
                &TweenValue::from_components(source.kind as u8, parts)
                    .ok_or(TweenOutcome::BindingInvalidated)?,
            );
        }
        if self.write_value(world, value).is_some() {
            return Ok(());
        }
        Err(if world.is_alive(self.entity()) {
            TweenOutcome::BindingInvalidated
        } else {
            TweenOutcome::TargetDestroyed
        })
    }

    fn write_value(&self, world: &mut World, value: &TweenValue) -> Option<()> {
        match &self.binding {
            TargetBinding::Component { entity, .. } | TargetBinding::Field { entity, .. } => {
                self.field()?.write(world, *entity, value.saturated())
            }
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            TargetBinding::Transform { entity, property } => {
                match (*property, value) {
                    #[cfg(feature = "dimension-2d")]
                    (TransformProperty::LocalPosition2D, &TweenValue::Vec2(v)) => {
                        world
                            .get_component_mut::<LocalTransform2D>(*entity)?
                            .position = v
                    }
                    #[cfg(feature = "dimension-2d")]
                    (TransformProperty::LocalRotation2D, &TweenValue::F32(v)) => {
                        world
                            .get_component_mut::<LocalTransform2D>(*entity)?
                            .rotation = v
                    }
                    #[cfg(feature = "dimension-2d")]
                    (TransformProperty::LocalScale2D, &TweenValue::Vec2(v)) => {
                        world.get_component_mut::<LocalTransform2D>(*entity)?.scale = v
                    }
                    #[cfg(feature = "dimension-3d")]
                    (TransformProperty::LocalPosition3D, &TweenValue::Vec3(v)) => {
                        world
                            .get_component_mut::<LocalTransform3D>(*entity)?
                            .position = v
                    }
                    #[cfg(feature = "dimension-3d")]
                    (TransformProperty::LocalRotation3D, &TweenValue::Quat(v)) => {
                        world
                            .get_component_mut::<LocalTransform3D>(*entity)?
                            .rotation = v
                    }
                    #[cfg(feature = "dimension-3d")]
                    (TransformProperty::LocalScale3D, &TweenValue::Vec3(v)) => {
                        world.get_component_mut::<LocalTransform3D>(*entity)?.scale = v
                    }
                    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
                    _ => return self.write_world(world, *entity, *property, *value),
                    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
                    _ => return None,
                }
                Some(())
            }
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => None,
            TargetBinding::Named(_)
            | TargetBinding::Output(_)
            | TargetBinding::Adapter(_)
            | TargetBinding::Channels { .. } => None,
        }
    }

    fn byte_count(&self) -> usize {
        self.kind.byte_count()
    }
}

#[derive(Debug)]
enum TargetAccess {
    /// Where this writer last found its output's slot.
    Output(AtomicU32),
    Direct,
    Source(Box<ResolvedTarget>),
    Field(std::sync::Arc<crate::typed_binding::RegisteredField>),
    Adapter(Box<crate::adapters::ResolvedAdapter>),
}
