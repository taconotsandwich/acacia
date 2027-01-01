use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Entity};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Transform3D};
use glam::Vec3;

use crate::components::{CharacterController3D, CharacterShape3D, Collider3D, ColliderShape3D, Rigidbody3D};
use crate::resources::debug::{DebugDrawBuffer, DebugDrawCommand, PhysicsDebugConfig, PhysicsDebugFlags};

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
        Option<&'static CharacterController3D>,
        &'static Transform3D,
    ),
    Active,
>;

fn body_color(body_type: BodyType, is_trigger: bool) -> [f32; 4] {
    if is_trigger {
        COLOR_TRIGGER
    } else {
        match body_type {
            BodyType::Dynamic => COLOR_DYNAMIC,
            BodyType::Kinematic => COLOR_KINEMATIC,
            BodyType::Static => COLOR_STATIC,
        }
    }
}

pub fn physics_debug_draw(query: DebugQuery<'_>, config: Res<PhysicsDebugConfig>, mut buffer: ResMut<DebugDrawBuffer>) {
    if !config.enabled {
        return;
    }

    let flags = config.flags;

    for (_entity, rb, collider, character, transform) in query.iter() {
        let body_type = rb.map(|r| r.body_type()).unwrap_or(BodyType::Static);
        let is_trigger = collider.is_some_and(|c| c.is_trigger());
        let offset = collider.map_or(Vec3::ZERO, |c| c.offset());
        let center = transform.local_position().to_glam() + offset;

        if flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES)
            && let Some(collider) = collider
        {
            let color = body_color(body_type, is_trigger);
            match collider.shape() {
                ColliderShape3D::Sphere { radius } => {
                    buffer.push(DebugDrawCommand::WireSphere {
                        center,
                        radius: *radius,
                        color,
                    });
                }
                ColliderShape3D::Box { half_extents } => {
                    buffer.push(DebugDrawCommand::WireCube {
                        center,
                        half_extents: *half_extents,
                        color,
                    });
                }
                ColliderShape3D::Capsule { half_height, radius } => {
                    buffer.push(DebugDrawCommand::WireCapsule {
                        center,
                        half_height: *half_height,
                        radius: *radius,
                        color,
                    });
                }
                ColliderShape3D::Cylinder { half_height, radius } => {
                    buffer.push(DebugDrawCommand::WireCylinder {
                        center,
                        half_height: *half_height,
                        radius: *radius,
                        color,
                    });
                }
                ColliderShape3D::Cone { half_height, radius } => {
                    buffer.push(DebugDrawCommand::WireCone {
                        center,
                        half_height: *half_height,
                        radius: *radius,
                        color,
                    });
                }
                _ => {}
            }
        }

        if flags.contains(PhysicsDebugFlags::CHARACTER_SHAPE)
            && let Some(cc) = character
        {
            match &cc.shape {
                CharacterShape3D::Capsule { half_height, radius } => {
                    buffer.push(DebugDrawCommand::WireCapsule {
                        center: transform.local_position().to_glam(),
                        half_height: *half_height,
                        radius: *radius,
                        color: COLOR_CHARACTER,
                    });
                }
                CharacterShape3D::Box { half_extents } => {
                    buffer.push(DebugDrawCommand::WireCube {
                        center: transform.local_position().to_glam(),
                        half_extents: *half_extents,
                        color: COLOR_CHARACTER,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/systems/debug/mod.rs"]
mod tests;
