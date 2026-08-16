use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, LocalTransform3D};
use glam::Vec3;

use crate::components::character::{CharacterController3D, CharacterShape3D};
use crate::components::{BodyType3D, Collider3D, ColliderProps3D, Rigidbody3D};
use crate::resources::debug::{
    DebugDrawBuffer3D, DebugDrawCommand3D, PhysicsDebugConfig3D, PhysicsDebugFlags3D,
};

const COLOR_DYNAMIC: [f32; 4] = [0.2, 0.9, 0.2, 0.7];
const COLOR_KINEMATIC: [f32; 4] = [0.2, 0.5, 1.0, 0.7];
const COLOR_STATIC: [f32; 4] = [0.6, 0.6, 0.6, 0.5];
const COLOR_TRIGGER: [f32; 4] = [1.0, 0.9, 0.2, 0.5];
const COLOR_CHARACTER: [f32; 4] = [0.0, 0.8, 0.8, 0.7];

type DebugQuery<'w> = Query<
    'w,
    (
        Entity,
        Option<&'static Rigidbody3D>,
        Option<&'static Collider3D>,
        Option<&'static ColliderProps3D>,
        Option<&'static CharacterController3D>,
        &'static LocalTransform3D,
    ),
    Active,
>;

fn body_color(body_type: BodyType3D, is_trigger: bool) -> [f32; 4] {
    if is_trigger {
        COLOR_TRIGGER
    } else {
        match body_type {
            BodyType3D::Dynamic => COLOR_DYNAMIC,
            BodyType3D::Kinematic => COLOR_KINEMATIC,
            BodyType3D::Static => COLOR_STATIC,
        }
    }
}

pub fn physics_debug_draw(
    query: DebugQuery<'_>,
    config: Res<PhysicsDebugConfig3D>,
    mut buffer: ResMut<DebugDrawBuffer3D>,
) {
    if !config.enabled {
        return;
    }

    let flags = config.flags;

    for (_entity, rb, collider, props, character, transform) in query.iter() {
        let body_type = rb.map(|r| r.body_type).unwrap_or(BodyType3D::Static);
        let is_trigger = props.is_some_and(|p| p.is_trigger);
        let offset = props.map_or(Vec3::ZERO, |p| p.offset);
        let center = transform.position + offset;

        if flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES) {
            if let Some(collider) = collider {
                let color = body_color(body_type, is_trigger);
                match collider {
                    Collider3D::Sphere { radius } => {
                        buffer.push(DebugDrawCommand3D::WireSphere {
                            center,
                            radius: *radius,
                            color,
                        });
                    }
                    Collider3D::Box { half_extents } => {
                        buffer.push(DebugDrawCommand3D::WireCube {
                            center,
                            half_extents: *half_extents,
                            color,
                        });
                    }
                    Collider3D::Capsule {
                        half_height,
                        radius,
                    } => {
                        buffer.push(DebugDrawCommand3D::WireCapsule {
                            center,
                            half_height: *half_height,
                            radius: *radius,
                            color,
                        });
                    }
                    Collider3D::Cylinder {
                        half_height,
                        radius,
                    } => {
                        buffer.push(DebugDrawCommand3D::WireCylinder {
                            center,
                            half_height: *half_height,
                            radius: *radius,
                            color,
                        });
                    }
                    Collider3D::Cone {
                        half_height,
                        radius,
                    } => {
                        buffer.push(DebugDrawCommand3D::WireCone {
                            center,
                            half_height: *half_height,
                            radius: *radius,
                            color,
                        });
                    }
                    _ => {}
                }
            }
        }

        if flags.contains(PhysicsDebugFlags3D::CHARACTER_SHAPE) {
            if let Some(cc) = character {
                match &cc.shape {
                    CharacterShape3D::Capsule {
                        half_height,
                        radius,
                    } => {
                        buffer.push(DebugDrawCommand3D::WireCapsule {
                            center: transform.position,
                            half_height: *half_height,
                            radius: *radius,
                            color: COLOR_CHARACTER,
                        });
                    }
                    CharacterShape3D::Box { half_extents } => {
                        buffer.push(DebugDrawCommand3D::WireCube {
                            center: transform.position,
                            half_extents: *half_extents,
                            color: COLOR_CHARACTER,
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_color_dynamic() {
        assert_eq!(body_color(BodyType3D::Dynamic, false), COLOR_DYNAMIC);
    }

    #[test]
    fn body_color_kinematic() {
        assert_eq!(body_color(BodyType3D::Kinematic, false), COLOR_KINEMATIC);
    }

    #[test]
    fn body_color_static() {
        assert_eq!(body_color(BodyType3D::Static, false), COLOR_STATIC);
    }

    #[test]
    fn body_color_trigger_overrides_body_type() {
        assert_eq!(body_color(BodyType3D::Dynamic, true), COLOR_TRIGGER);
        assert_eq!(body_color(BodyType3D::Static, true), COLOR_TRIGGER);
    }
}
