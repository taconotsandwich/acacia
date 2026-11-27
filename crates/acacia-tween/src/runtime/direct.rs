use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use crate::{
    TweenError, TweenHandle, TweenSettings, TweenValue,
    clip::ClipContent,
    target::{TargetBinding, TransformProperty},
};

pub enum TweenStart {
    Transform {
        entity: Entity,
        property: TransformProperty,
        to: TweenValue,
    },
    Field {
        entity: Entity,
        component: ComponentTypeId,
        byte_offset: u32,
        to: TweenValue,
    },
    Delay,
}

impl TweenStart {
    pub fn play(
        self,
        world: &mut World,
        settings: TweenSettings,
        duration: f64,
    ) -> Result<TweenHandle, TweenError> {
        let (target, to) = match self {
            Self::Transform {
                entity,
                property,
                to,
            } if property.is_local() => {
                return super::play_local_transform(
                    world,
                    entity,
                    property,
                    to.kind(),
                    None,
                    to,
                    settings,
                    duration,
                );
            }
            Self::Transform {
                entity,
                property,
                to,
            } => (TargetBinding::Transform { entity, property }, to),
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
        let content = ClipContent::To {
            target,
            kind: to.kind(),
            from: None,
            to,
            duration,
            effect: None,
        };
        super::play_node(world, content, settings, duration)
    }
}
