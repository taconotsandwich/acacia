use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenSettings, TweenTarget, TweenType, TweenValue};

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
    let Ok(handle) = clip.play(world) else {
        return false;
    };
    let valid = handle.seek(world, f64::from(t)).is_ok() && handle.is_active(&world);
    handle.kill(world).unwrap();
    valid
}

pub(super) fn write_interpolated_value(
    world: &mut World,
    entity: Entity,
    property: &TweenProperty,
    from: &TweenValue,
    to: &TweenValue,
    t: f32,
) -> bool {
    match (property, *from, *to) {
        (TweenProperty::Position, TweenValue::Vec3(a), TweenValue::Vec3(b)) => {
            sample(world, TweenTarget::local_position_3d(entity), a, b, t)
        }
        (TweenProperty::Scale, TweenValue::Vec3(a), TweenValue::Vec3(b)) => {
            sample(world, TweenTarget::local_scale_3d(entity), a, b, t)
        }
        (TweenProperty::Rotation, TweenValue::Quat(a), TweenValue::Quat(b)) => {
            sample(world, TweenTarget::local_rotation_3d(entity), a, b, t)
        }
        (TweenProperty::UniformScale, TweenValue::F32(a), TweenValue::F32(b)) => {
            sample(world, TweenTarget::uniform_scale_3d(entity), a, b, t)
        }
        (
            TweenProperty::Float {
                component_type,
                byte_offset,
            },
            TweenValue::F32(a),
            TweenValue::F32(b),
        ) => sample(
            world,
            TweenTarget::field(entity, *component_type, *byte_offset),
            a,
            b,
            t,
        ),
        (
            TweenProperty::Color {
                component_type,
                byte_offset,
            },
            TweenValue::Vec4(a),
            TweenValue::Vec4(b),
        ) => sample(
            world,
            TweenTarget::field(entity, *component_type, *byte_offset),
            a,
            b,
            t,
        ),
        _ => false,
    }
}
