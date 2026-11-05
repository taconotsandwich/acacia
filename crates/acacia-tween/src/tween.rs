use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Quat, Vec3};

use crate::{
    TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType, TweenValue,
    clip::ClipContent,
    runtime,
    target::{TargetBinding, TransformProperty},
};

/// Immediate playback conveniences over the same definitions clips prepare.
pub struct Tween;

impl Tween {
    /// Builds a sequence to play once, without the per-child clips that make a
    /// [`crate::TweenClip`] replayable. It holds the world until it plays, because
    /// each child is resolved against it as it is added.
    pub fn sequence(world: &mut World) -> Result<crate::OneShotSequence<'_>, TweenError> {
        crate::OneShotSequence::new(world)
    }
    pub fn float(
        world: &mut World,
        entity: Entity,
        binding: crate::TweenBinding<f32>,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(
            world,
            TweenTarget::component(entity, binding)?,
            to,
            duration,
            settings,
        )
    }
    pub fn color<T: crate::TweenRgba>(
        world: &mut World,
        entity: Entity,
        binding: crate::TweenBinding<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(
            world,
            TweenTarget::component(entity, binding)?,
            to,
            duration,
            settings,
        )
    }
    #[inline(always)]
    pub fn to<T: TweenType>(
        world: &mut World,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::start(world, target, None, to, duration, settings)
    }
    #[inline(always)]
    pub fn from_to<T: TweenType>(
        world: &mut World,
        target: TweenTarget<T>,
        from: T,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        let from = from
            .into_value()
            .validated()
            .ok_or(TweenError::InvalidValue)?;
        Self::start(world, target, Some(from), to, duration, settings)
    }
    #[inline(always)]
    fn start<T: TweenType>(
        world: &mut World,
        target: TweenTarget<T>,
        from: Option<TweenValue>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        if let TargetBinding::Transform { entity, property } = target.binding {
            if property.is_local() {
                let to = ClipContent::animation_end(to, duration, &settings)?;
                return runtime::play_local_transform(
                    world,
                    entity,
                    property,
                    T::KIND,
                    from,
                    to,
                    settings,
                    duration,
                );
            }
        }
        let content = ClipContent::animation(target, from, to, duration, &settings)?;
        runtime::play_node(world, content, settings, duration)
    }
    pub fn delay(world: &mut World, duration: f64) -> Result<TweenHandle, TweenError> {
        crate::error::validate_time(duration)?;
        runtime::play_node(
            world,
            ClipContent::Delay(duration),
            TweenSettings::default(),
            duration,
        )
    }
    #[inline(always)]
    fn local_transform<T: TweenType>(
        world: &mut World,
        entity: Entity,
        property: TransformProperty,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        let to = ClipContent::animation_end(to, duration, &settings)?;
        runtime::play_local_transform(
            world,
            entity,
            property,
            T::KIND,
            None,
            to,
            settings,
            duration,
        )
    }
    pub fn position(
        world: &mut World,
        entity: Entity,
        to: Vec3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::local_transform(
            world,
            entity,
            TransformProperty::LocalPosition3D,
            to,
            duration,
            settings,
        )
    }
    pub fn rotation(
        world: &mut World,
        entity: Entity,
        to: Quat,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::local_transform(
            world,
            entity,
            TransformProperty::LocalRotation3D,
            to,
            duration,
            settings,
        )
    }
    pub fn scale(
        world: &mut World,
        entity: Entity,
        to: Vec3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::local_transform(
            world,
            entity,
            TransformProperty::LocalScale3D,
            to,
            duration,
            settings,
        )
    }
    pub fn uniform_scale(
        world: &mut World,
        entity: Entity,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(
            world,
            TweenTarget::uniform_scale_3d(entity)?,
            to,
            duration,
            settings,
        )
    }
    pub fn kill_all(world: &mut World, entity: Entity) {
        runtime::kill_all(world, entity);
    }
    pub fn active_count(world: &World) -> u32 {
        runtime::active_count(world)
    }
}
