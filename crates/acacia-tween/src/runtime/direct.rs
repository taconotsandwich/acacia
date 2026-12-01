use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use crate::{
    TweenError, TweenHandle, TweenSettings,
    clip::ClipContent,
    target::{TargetBinding, TransformProperty},
};
use acacia_value::Value;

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
                let shape = to.shape();
                return super::play_local_transform(world, entity, property, shape, None, to, settings, duration);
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
                return super::play_node(world, ClipContent::Delay(duration), settings, duration);
            }
        };
        let shape = to.shape();
        let content = ClipContent::To {
            target,
            kind: shape,
            from: None,
            to,
            duration,
            effect: None,
        };
        super::play_node(world, content, settings, duration)
    }
}
