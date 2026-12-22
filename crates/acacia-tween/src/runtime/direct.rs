use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use crate::{
    TweenBindings, TweenClip, TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType,
    clip::ClipContent,
    error::validate_time,
    target::{TargetBinding, TransformProperty},
};
use acacia_value::{Value, ValueShape};

pub enum TweenStart {
    Transform {
        entity: Entity,
        property: TransformProperty,
        to: Value,
    },
    Field {
        entity: Entity,
        component: ComponentTypeId,
        byte_offset: u32,
        to: Value,
    },
    Delay,
}

impl TweenStart {
    pub fn play(self, world: &mut World, settings: TweenSettings, duration: f64) -> Result<TweenHandle, TweenError> {
        let (target, to) = match self {
            Self::Transform { entity, property, to } if property.is_local() => {
                let start = Start::LocalTransform {
                    entity,
                    property,
                    shape: to.shape(),
                    from: None,
                    to,
                    settings,
                    duration,
                };
                return start.play(world);
            }
            Self::Transform { entity, property, to } => (TargetBinding::Transform { entity, property }, to),
            Self::Field {
                entity,
                component,
                byte_offset,
                to,
            } => (
                TargetBinding::Field {
                    entity,
                    component,
                    byte_offset,
                },
                to,
            ),
            Self::Delay => {
                let content = ClipContent::Delay(duration);
                return Start::Node {
                    content,
                    settings,
                    duration,
                }
                .play(world);
            }
        };
        let content = ClipContent::To {
            target,
            kind: to.shape(),
            from: None,
            to,
            duration,
            effect: None,
        };
        Start::Node {
            content,
            settings,
            duration,
        }
        .play(world)
    }
}

/// A playback to admit, checked as far as it can be without the world.
pub(crate) enum Start {
    LocalTransform {
        entity: Entity,
        property: TransformProperty,
        shape: ValueShape,
        from: Option<Value>,
        to: Value,
        settings: TweenSettings,
        duration: f64,
    },
    Node {
        content: ClipContent,
        settings: TweenSettings,
        duration: f64,
    },
    Clip {
        clip: TweenClip,
        bindings: TweenBindings,
    },
}

impl Start {
    /// An animation of `target`. A local transform keeps its entity and property
    /// apart, so admission writes them straight into the slot.
    #[inline(always)]
    pub(crate) fn animation<T: TweenType>(
        target: TweenTarget<T>,
        from: Option<Value>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        if let TargetBinding::Transform { entity, property } = target.binding
            && property.is_local()
        {
            let to = ClipContent::animation_end(to, duration, &settings)?;
            return Ok(Self::LocalTransform {
                entity,
                property,
                shape: T::SHAPE,
                from,
                to,
                settings,
                duration,
            });
        }
        let content = ClipContent::animation(target, from, to, duration, &settings)?;
        Ok(Self::Node {
            content,
            settings,
            duration,
        })
    }

    pub(crate) fn delay(duration: f64) -> Result<Self, TweenError> {
        validate_time(duration)?;
        Ok(Self::Node {
            content: ClipContent::Delay(duration),
            settings: TweenSettings::default(),
            duration,
        })
    }

    #[inline(always)]
    pub(crate) fn play(self, world: &mut World) -> Result<TweenHandle, TweenError> {
        match self {
            Self::LocalTransform {
                entity,
                property,
                shape,
                from,
                to,
                settings,
                duration,
            } => super::play_local_transform(world, entity, property, shape, from, to, settings, duration),
            Self::Node {
                content,
                settings,
                duration,
            } => super::play_node(world, content, settings, duration),
            Self::Clip { clip, bindings } => super::play(world, &clip, &bindings),
        }
    }
}
