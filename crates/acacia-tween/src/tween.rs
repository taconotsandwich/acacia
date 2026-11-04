use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Quat, Vec3};

use crate::{
    TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType, clip::ClipContent, runtime,
};

/// Immediate playback conveniences over the same definitions clips prepare.
pub struct Tween;

impl Tween {
    /// Builds a sequence to play once, without the per-child clips that make a
    /// [`crate::TweenClip`] replayable.
    pub fn sequence() -> crate::OneShotSequence {
        crate::OneShotSequence::new()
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
    pub fn to<T: TweenType>(
        world: &mut World,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        let content = ClipContent::animation(target, None, to, duration, &settings)?;
        runtime::play_node(world, content, settings, duration)
    }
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
        let content = ClipContent::animation(target, Some(from), to, duration, &settings)?;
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
    pub fn position(
        world: &mut World,
        entity: Entity,
        to: Vec3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(
            world,
            TweenTarget::local_position_3d(entity)?,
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
        Self::to(
            world,
            TweenTarget::local_rotation_3d(entity)?,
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
        Self::to(
            world,
            TweenTarget::local_scale_3d(entity)?,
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
