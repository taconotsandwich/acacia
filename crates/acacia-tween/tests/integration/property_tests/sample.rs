use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenSettings, TweenTarget, TweenType};
use acacia_value::Value;

// Test cases use one compact descriptor; every sample runs the real clip evaluator.
pub(super) enum TweenProperty {
    Position,
    Rotation,
    Scale,
    UniformScale,
    Float {
        component_type: ComponentTypeId,
        byte_offset: u32,
    },
    Color {
        component_type: ComponentTypeId,
        byte_offset: u32,
    },
}

fn sample<T: TweenType>(
    world: &mut World,
    target: Result<TweenTarget<T>, acacia_tween::TweenError>,
    from: T,
    to: T,
    t: f32,
) -> bool {
    let Ok(target) = target else {
        return false;
    };
    let Ok(clip) = TweenClip::from_to(target, from, to, 1.0, TweenSettings::default()) else {
        return false;
    };
    let Ok(handle) = acacia_tween::engine::clip_play(&clip, world) else {
        return false;
    };
    let valid = acacia_tween::engine::handle_seek(&handle, world, f64::from(t)).is_ok()
        && acacia_tween::engine::handle_is_active(&handle, world);
    acacia_tween::engine::handle_kill(&handle, world).unwrap();
    valid
}

pub(super) fn write_interpolated_value(
    world: &mut World,
    entity: Entity,
    property: &TweenProperty,
    from: &Value,
    to: &Value,
    t: f32,
) -> bool {
    match (property, from, to) {
        (TweenProperty::Position, &Value::Vec3(a), &Value::Vec3(b)) => {
            sample(world, TweenTarget::local_position_3d(entity), a, b, t)
        }
        (TweenProperty::Scale, &Value::Vec3(a), &Value::Vec3(b)) => {
            sample(world, TweenTarget::local_scale_3d(entity), a, b, t)
        }
        (TweenProperty::Rotation, &Value::Quat(a), &Value::Quat(b)) => {
            sample(world, TweenTarget::local_rotation_3d(entity), a, b, t)
        }
        (TweenProperty::UniformScale, &Value::Float(a), &Value::Float(b)) => {
            sample(world, TweenTarget::uniform_scale_3d(entity), a as f32, b as f32, t)
        }
        (
            TweenProperty::Float {
                component_type,
                byte_offset,
            },
            &Value::Float(a),
            &Value::Float(b),
        ) => sample(
            world,
            acacia_tween::engine::target_field(entity, *component_type, *byte_offset),
            a as f32,
            b as f32,
            t,
        ),
        (
            TweenProperty::Color {
                component_type,
                byte_offset,
            },
            &Value::Vec4(a),
            &Value::Vec4(b),
        ) => sample(
            world,
            acacia_tween::engine::target_field(entity, *component_type, *byte_offset),
            a,
            b,
            t,
        ),
        _ => false,
    }
}
