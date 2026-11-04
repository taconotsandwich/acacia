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
    access: TargetAccess,
    /// Scratch for walking a world-space target's parents. Only those allocate it.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub ancestors: Option<Box<std::sync::Mutex<Vec<Entity>>>>,
}

impl ResolvedTarget {
    pub fn new(
        world: &World,
        binding: TargetBinding,
        kind: TweenValueKind,
    ) -> Result<Self, crate::TweenError> {
        let access = match &binding {
            TargetBinding::Output(output) => {
                if output.state.read().kind() != kind {
                    return Err(crate::TweenError::TypeMismatch);
                }
                TargetAccess::Output(Box::new(crate::output::ResolvedOutput {
                    owner: crate::TweenId::INVALID,
                }))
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
            matches!(binding, TargetBinding::Transform { property, .. } if (property as u8) >= 6)
                .then(Box::default);
        Ok(Self {
            binding,
            kind,
            access,
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            ancestors,
        })
    }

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

    pub(super) fn output(&self) -> Option<&crate::output::OutputTarget> {
        if let TargetBinding::Output(output) = &self.binding {
            Some(output)
        } else {
            self.source().and_then(|source| source.output())
        }
    }
    pub(super) fn set_output_owner(&mut self, id: crate::TweenId) {
        match &mut self.access {
            TargetAccess::Output(output) => output.owner = id,
            TargetAccess::Source(source) => source.set_output_owner(id),
            _ => {}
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
        if let TargetAccess::Output(output) = &self.access {
            target.set_output_owner(output.owner);
        }
        if let TargetAccess::Adapter(adapter) = &mut target.access {
            adapter.restore_physical_field(world);
        }
        Ok(target)
    }

    pub(super) fn is_world(&self) -> bool {
        self.source().is_some_and(|source| source.is_world())
            || matches!(self.binding, TargetBinding::Transform { property, .. } if (property as u8) >= 6)
    }

    /// Whether only a structural change (spawn, despawn, or component add or
    /// remove) can invalidate this target, as long as no writer can break its
    /// value (see [`Self::is_value_sensitive`]). Tween writes stay finite, so
    /// values hold. Adapters and world-space paths read state the structural
    /// epoch does not cover. An output's value is only ever a validated sample,
    /// and no world state can invalidate it.
    pub(super) fn is_guarded_by_structure(&self) -> bool {
        if let Some(source) = self.source() {
            return source.is_guarded_by_structure();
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
    pub(super) fn is_value_sensitive(&self) -> bool {
        matches!(
            self.kind,
            TweenValueKind::Quaternion | TweenValueKind::Color
        )
    }

    /// Whether this target writes a named field, which may be part of another
    /// target's value.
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
    /// the CPU if copied whole, and a tick does this once per tween.
    pub fn write(&self, world: &mut World, value: &TweenValue) -> Result<(), TweenOutcome> {
        measure_stage!(Writes);
        measure_count!(writes);
        if value.kind() != self.kind {
            return Err(TweenOutcome::BindingInvalidated);
        }
        if let (TargetBinding::Output(output), TargetAccess::Output(access)) =
            (&self.binding, &self.access)
        {
            return world
                .get_resource_mut::<crate::output::OutputQueue>()
                .ok_or(TweenOutcome::BindingInvalidated)?
                .write(output, value.saturated(), access.owner);
        }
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
            if a == b && !self.has_adapter() {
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

    pub(super) fn ownership_keys(&self) -> impl Iterator<Item = (u64, u64)> {
        use core::hash::{Hash, Hasher};
        let mut hasher = OwnerHasher::default();
        self.entity().hash(&mut hasher);
        let range = self
            .physical_range()
            .map(|(owner, start, length)| {
                owner.hash(&mut hasher);
                start / 4..(start + length).div_ceil(4)
            })
            .unwrap_or(0..0);
        let owner = hasher.finish();
        // Hash collisions only add candidates: overlaps still decides conflicts.
        range.map(move |word| (owner, word))
    }

    pub(super) fn ownership_key_count(&self) -> usize {
        self.physical_range().map_or(0, |(_, start, length)| {
            ((start + length).div_ceil(4) - start / 4) as usize
        })
    }

    fn physical_range(&self) -> Option<(PhysicalOwner<'_>, u64, u64)> {
        match &self.binding {
            TargetBinding::Output(output) => Some((
                PhysicalOwner::Resource(2, output.state.id.into()),
                0,
                self.byte_count() as u64,
            )),
            TargetBinding::Adapter(target) => {
                let adapter = self.adapter()?;
                if let Some((kind, id, start, length)) = adapter.resource_range() {
                    Some((PhysicalOwner::Resource(kind, id), start, length))
                } else {
                    Some(adapter.component_range().map_or(
                        (PhysicalOwner::Adapter(target), 0, self.byte_count() as u64),
                        |(component, start, length)| {
                            (PhysicalOwner::Component(component), start, length)
                        },
                    ))
                }
            }
            TargetBinding::Component { component, .. } => Some((
                PhysicalOwner::Component(*component),
                self.field()?.byte_offset.into(),
                self.byte_count() as u64,
            )),
            TargetBinding::Channels { mask, .. } => {
                let source = self.source()?;
                let (component, start, length) = source.physical_range()?;
                // Parent rotation can make one world position axis touch several
                // local coordinates. Adapters own an entire logical property, including
                // its restoration state. Preserve both against partial writers.
                if source.adapter().is_some()
                    || matches!(
                        source.binding,
                        TargetBinding::Transform {
                            property: crate::target::TransformProperty::WorldPosition2D
                                | crate::target::TransformProperty::WorldPosition3D,
                            ..
                        }
                    )
                {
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
                PhysicalOwner::Component(*component),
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
                Some((PhysicalOwner::Component(component), offset as u64, bytes))
            }
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => None,
            TargetBinding::Named(_) => None,
        }
    }
}

#[derive(Default)]
struct OwnerHasher(u64);

impl core::hash::Hasher for OwnerHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_ne_bytes(word))
                .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
enum PhysicalOwner<'a> {
    Resource(u8, u128),
    Component(ComponentTypeId),
    Adapter(&'a crate::adapters::AdapterTarget),
}

#[derive(Debug)]
enum TargetAccess {
    Output(Box<crate::output::ResolvedOutput>),
    Direct,
    Source(Box<ResolvedTarget>),
    Field(std::sync::Arc<crate::typed_binding::RegisteredField>),
    Adapter(Box<crate::adapters::ResolvedAdapter>),
}
