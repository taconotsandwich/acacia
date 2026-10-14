//! TweenProperty target enum and value-write helper (see spec 7f §4.2, §4.11).

use acacia_core::ComponentTypeId;
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use glam::{Quat, Vec3};

use crate::pool::TweenValue;

mod read;
pub(crate) use read::read_current_value;

/// Tween target: which property of which component receives interpolated values.
/// See spec 7f §4.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenProperty {
    /// `LocalTransform3D.position` (Vec3, component-wise lerp).
    Position,
    /// `LocalTransform3D.rotation` (Quat, slerp).
    Rotation,
    /// `LocalTransform3D.scale` (Vec3, component-wise lerp).
    Scale,
    /// `LocalTransform3D.scale`, scalar lerp broadcast to all three components.
    UniformScale,
    /// Arbitrary `f32` field at `byte_offset` within a registered component.
    Float {
        component_type: ComponentTypeId,
        byte_offset: u32,
    },
    /// Arbitrary `Vec4` color field at `byte_offset` within a registered component.
    Color {
        component_type: ComponentTypeId,
        byte_offset: u32,
    },
}

impl TweenProperty {
    pub fn value_kind(self) -> crate::value::TweenValueKind {
        use crate::value::TweenValueKind;
        match self {
            Self::Position | Self::Scale => TweenValueKind::Vector3,
            Self::Rotation => TweenValueKind::Quaternion,
            Self::UniformScale | Self::Float { .. } => TweenValueKind::Scalar,
            Self::Color { .. } => TweenValueKind::Vector4,
        }
    }
}

/// Interpolate `from` -> `to` by `t` and write the result into the entity's
/// component memory. Returns `false` when the entity is dead or the targeted
/// component is missing, inaccessible by bytes, out of bounds, or paired with
/// a mismatched value variant; the caller is expected to free the tween slot in
/// that case (spec 7f §4.11).
pub fn write_interpolated_value(
    world: &mut World,
    entity: Entity,
    property: &TweenProperty,
    from: &TweenValue,
    to: &TweenValue,
    t: f32,
) -> bool {
    match *property {
        TweenProperty::Position => {
            let (TweenValue::Vec3(a), TweenValue::Vec3(b)) = (*from, *to) else {
                return false;
            };
            let v = Vec3::lerp(a, b, t);
            write_position_field(world, entity, v)
        }
        TweenProperty::Rotation => {
            let (TweenValue::Quat(a), TweenValue::Quat(b)) = (*from, *to) else {
                return false;
            };
            let q = Quat::slerp(a, b, t);
            #[cfg(feature = "dimension-3d")]
            {
                let Some(lt) = world.get_component_mut::<LocalTransform3D>(entity) else {
                    return false;
                };
                lt.rotation = q;
                true
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                let _ = (world, entity, q);
                false
            }
        }
        TweenProperty::Scale => {
            let (TweenValue::Vec3(a), TweenValue::Vec3(b)) = (*from, *to) else {
                return false;
            };
            let v = Vec3::lerp(a, b, t);
            write_scale_field(world, entity, v)
        }
        TweenProperty::UniformScale => {
            let (TweenValue::F32(a), TweenValue::F32(b)) = (*from, *to) else {
                return false;
            };
            let uniform = a + (b - a) * t;
            write_scale_field(world, entity, Vec3::splat(uniform))
        }
        TweenProperty::Float {
            component_type,
            byte_offset,
        } => {
            let (TweenValue::F32(a), TweenValue::F32(b)) = (*from, *to) else {
                return false;
            };
            let v = a + (b - a) * t;
            let Some(bytes) = world.get_component_bytes_mut_by_id(entity, component_type) else {
                return false;
            };
            let off = byte_offset as usize;
            let Some(dst) = bytes.get_mut(off..off + 4) else {
                return false;
            };
            dst.copy_from_slice(&v.to_ne_bytes());
            true
        }
        TweenProperty::Color {
            component_type,
            byte_offset,
        } => {
            let (TweenValue::Vec4(a), TweenValue::Vec4(b)) = (*from, *to) else {
                return false;
            };
            let v = a + (b - a) * t;
            let Some(bytes) = world.get_component_bytes_mut_by_id(entity, component_type) else {
                return false;
            };
            let off = byte_offset as usize;
            let Some(dst) = bytes.get_mut(off..off + 16) else {
                return false;
            };
            for (chunk, value) in dst.as_chunks_mut::<4>().0.iter_mut().zip(v.to_array()) {
                chunk.copy_from_slice(&value.to_ne_bytes());
            }
            true
        }
    }
}

/// Write a `Vec3` position into the entity's transform, preferring the 2D
/// `LocalTransform2D` (writing the xy components) and falling back to the 3D
/// `LocalTransform3D`. Returns `false` if neither component is present.
fn write_position_field(world: &mut World, entity: Entity, value: Vec3) -> bool {
    #[cfg(feature = "dimension-2d")]
    {
        if let Some(lt) = world.get_component_mut::<LocalTransform2D>(entity) {
            lt.position = value.truncate();
            return true;
        }
    }
    #[cfg(feature = "dimension-3d")]
    {
        let Some(lt) = world.get_component_mut::<LocalTransform3D>(entity) else {
            return false;
        };
        lt.position = value;
        true
    }
    #[cfg(not(feature = "dimension-3d"))]
    {
        let _ = (world, entity, value);
        false
    }
}

/// As [`write_position_field`] but for the scale field.
fn write_scale_field(world: &mut World, entity: Entity, value: Vec3) -> bool {
    #[cfg(feature = "dimension-2d")]
    {
        if let Some(lt) = world.get_component_mut::<LocalTransform2D>(entity) {
            lt.scale = value.truncate();
            return true;
        }
    }
    #[cfg(feature = "dimension-3d")]
    {
        let Some(lt) = world.get_component_mut::<LocalTransform3D>(entity) else {
            return false;
        };
        lt.scale = value;
        true
    }
    #[cfg(not(feature = "dimension-3d"))]
    {
        let _ = (world, entity, value);
        false
    }
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/property/mod.rs"]
mod tests;
