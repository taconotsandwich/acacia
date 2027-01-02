use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::World;

use crate::{
    Tween, TweenBinding, TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType,
    runtime::{self, direct::Start},
    value_ops,
};
use acacia_value::ValueShape;

/// Immediate playback conveniences over the same definitions clips prepare, for
/// engine code that holds the world.
pub struct WorldTween;

impl WorldTween {
    /// Builds a sequence to play once, without the per-child clips that make a
    /// [`crate::TweenClip`] replayable. It holds the world until it plays, because
    /// each child is resolved against it as it is added.
    pub fn sequence(world: &mut World) -> Result<crate::runtime::OneShotSequence<'_>, TweenError> {
        crate::runtime::OneShotSequence::new(world)
    }
    pub fn float(
        world: &mut World,
        entity: Entity,
        binding: TweenBinding<f32>,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(world, TweenTarget::component(entity, binding)?, to, duration, settings)
    }
    pub fn color<T: TweenType>(
        world: &mut World,
        entity: Entity,
        binding: TweenBinding<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        require_rgba::<T>()?;
        Self::to(world, TweenTarget::component(entity, binding)?, to, duration, settings)
    }
    #[inline(always)]
    pub fn to<T: TweenType>(
        world: &mut World,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Start::animation(target, None, to, duration, settings)?.play(world)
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
        let from = value_ops::validated(from.into_value()).ok_or(TweenError::InvalidValue)?;
        Start::animation(target, Some(from), to, duration, settings)?.play(world)
    }
    pub fn delay(world: &mut World, duration: f64) -> Result<TweenHandle, TweenError> {
        Start::delay(duration)?.play(world)
    }
    pub fn position(
        world: &mut World,
        entity: Entity,
        to: Vector3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(world, TweenTarget::local_position_3d(entity)?, to, duration, settings)
    }
    pub fn rotation(
        world: &mut World,
        entity: Entity,
        to: Quaternion,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(world, TweenTarget::local_rotation_3d(entity)?, to, duration, settings)
    }
    pub fn scale(
        world: &mut World,
        entity: Entity,
        to: Vector3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(world, TweenTarget::local_scale_3d(entity)?, to, duration, settings)
    }
    pub fn uniform_scale(
        world: &mut World,
        entity: Entity,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        Self::to(world, TweenTarget::uniform_scale_3d(entity)?, to, duration, settings)
    }
    pub fn kill_all(world: &mut World, entity: Entity) {
        runtime::kill_all(world, entity);
    }
    pub fn active_count(world: &World) -> u32 {
        runtime::active_count(world)
    }
}

/// Starts a script asks for. A script holds this resource but not the world, so
/// each start reserves its playback and returns the handle at once; the next
/// scheduled tween step admits it in the order it was asked for, together with
/// the controls and kills queued around it. A start the world then refuses, such
/// as one whose target has gone, retires its handle without playing.
impl Tween {
    /// Animates `target` from its value when the tween starts to `to`.
    pub fn to<T: TweenType>(
        &mut self,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        let start = Start::animation(target, None, to, duration, settings)?;
        self.request_start(start)
    }

    /// Waits for `duration` seconds, for attaching completion to.
    pub fn delay(&mut self, duration: f64) -> Result<TweenHandle, TweenError> {
        let start = Start::delay(duration)?;
        self.request_start(start)
    }

    pub fn position(
        &mut self,
        entity: Entity,
        to: Vector3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        self.to(TweenTarget::local_position_3d(entity)?, to, duration, settings)
    }

    pub fn rotation(
        &mut self,
        entity: Entity,
        to: Quaternion,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        self.to(TweenTarget::local_rotation_3d(entity)?, to, duration, settings)
    }

    pub fn scale(
        &mut self,
        entity: Entity,
        to: Vector3,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        self.to(TweenTarget::local_scale_3d(entity)?, to, duration, settings)
    }

    pub fn uniform_scale(
        &mut self,
        entity: Entity,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        self.to(TweenTarget::uniform_scale_3d(entity)?, to, duration, settings)
    }

    pub fn float(
        &mut self,
        entity: Entity,
        binding: TweenBinding<f32>,
        to: f32,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        self.to(TweenTarget::component(entity, binding)?, to, duration, settings)
    }

    /// Animates an RGBA field: `Color`, or `Vector4` for unrestricted values.
    pub fn color<T: TweenType>(
        &mut self,
        entity: Entity,
        binding: TweenBinding<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<TweenHandle, TweenError> {
        require_rgba::<T>()?;
        self.to(TweenTarget::component(entity, binding)?, to, duration, settings)
    }

    /// Kills every playback that writes to `entity`, and every start asked for
    /// before this call that would.
    pub fn kill_all(&mut self, entity: Entity) -> Result<(), TweenError> {
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        self.request_kill_all(entity);
        Ok(())
    }

    /// Live playbacks, counting starts not yet admitted.
    pub fn active_count(&self) -> u32 {
        (self.live_count() + self.pending_starts()) as u32
    }
}

/// RGBA targets take `Color` or `Vector4`.
pub(crate) fn require_rgba<T: TweenType>() -> Result<(), TweenError> {
    if matches!(T::SHAPE, ValueShape::Color | ValueShape::Vec4) {
        Ok(())
    } else {
        Err(TweenError::TypeMismatch)
    }
}
