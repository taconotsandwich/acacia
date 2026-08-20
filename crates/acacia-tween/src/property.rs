//! TweenProperty target enum and value-write helper (see spec 7f §4.2, §4.11).

use acacia_core::ComponentTypeId;
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
use glam::{Quat, Vec3, Vec4};

use crate::pool::TweenValue;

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

/// Interpolate `from` -> `to` by `t` and write the result into the entity's
/// component memory. Returns `false` when the entity is dead or the targeted
/// component is missing; the caller is expected to free the tween slot in that
/// case (spec 7f §4.11).
///
/// # Safety
///
/// The active variant of each [`TweenValue`] union must match the variant
/// implied by `property`. Per spec §10.5 the byte offset in `Float`/`Color`
/// variants is a caller contract validated at registration time, not at write
/// time.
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
            // SAFETY: caller guarantees vec3_val is the active variant for Position.
            let a = unsafe { from.vec3_val };
            // SAFETY: caller guarantees vec3_val is the active variant for Position.
            let b = unsafe { to.vec3_val };
            let v = Vec3::lerp(a, b, t);
            write_position_field(world, entity, v)
        }
        TweenProperty::Rotation => {
            // SAFETY: caller guarantees quat_val is the active variant for Rotation.
            let a = unsafe { from.quat_val };
            // SAFETY: caller guarantees quat_val is the active variant for Rotation.
            let b = unsafe { to.quat_val };
            let q = Quat::slerp(a, b, t);
            #[cfg(feature = "dimension-3d")]
            {
                write_local_transform_field::<Quat>(
                    world,
                    entity,
                    core::mem::offset_of!(LocalTransform3D, rotation),
                    q,
                )
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                let _ = (world, entity, q);
                false
            }
        }
        TweenProperty::Scale => {
            // SAFETY: caller guarantees vec3_val is the active variant for Scale.
            let a = unsafe { from.vec3_val };
            // SAFETY: caller guarantees vec3_val is the active variant for Scale.
            let b = unsafe { to.vec3_val };
            let v = Vec3::lerp(a, b, t);
            write_scale_field(world, entity, v)
        }
        TweenProperty::UniformScale => {
            // SAFETY: caller guarantees f32_val is the active variant for UniformScale.
            let a = unsafe { from.f32_val };
            // SAFETY: caller guarantees f32_val is the active variant for UniformScale.
            let b = unsafe { to.f32_val };
            let uniform = a + (b - a) * t;
            write_scale_field(world, entity, Vec3::splat(uniform))
        }
        TweenProperty::Float {
            component_type,
            byte_offset,
        } => {
            // SAFETY: caller guarantees f32_val is the active variant for Float.
            let a = unsafe { from.f32_val };
            // SAFETY: caller guarantees f32_val is the active variant for Float.
            let b = unsafe { to.f32_val };
            let v = a + (b - a) * t;
            // SAFETY: type_id refers to a registered component; the caller is
            // responsible for offset correctness per spec §10.5.
            let base = match unsafe { world.get_component_ptr_mut_by_id(entity, component_type) } {
                Some(p) => p,
                None => return false,
            };
            // SAFETY: `base + byte_offset` lies inside the component bytes when
            // the registration is valid. `write_unaligned` tolerates any
            // alignment of the resulting address.
            unsafe {
                let dst = base.add(byte_offset as usize) as *mut f32;
                core::ptr::write_unaligned(dst, v);
            }
            true
        }
        TweenProperty::Color {
            component_type,
            byte_offset,
        } => {
            // SAFETY: caller guarantees vec4_val is the active variant for Color.
            let a = unsafe { from.vec4_val };
            // SAFETY: caller guarantees vec4_val is the active variant for Color.
            let b = unsafe { to.vec4_val };
            let v = a + (b - a) * t;
            // SAFETY: type_id refers to a registered component; the caller is
            // responsible for offset correctness per spec §10.5.
            let base = match unsafe { world.get_component_ptr_mut_by_id(entity, component_type) } {
                Some(p) => p,
                None => return false,
            };
            // SAFETY: `base + byte_offset` lies inside the component bytes when
            // the registration is valid. `write_unaligned` tolerates any
            // alignment of the resulting address.
            unsafe {
                let dst = base.add(byte_offset as usize) as *mut Vec4;
                core::ptr::write_unaligned(dst, v);
            }
            true
        }
    }
}

/// Write a value of type `T` at `field_offset` inside the entity's
/// `LocalTransform3D`. Returns `false` if the entity is dead or the component is
/// missing.
#[cfg(feature = "dimension-3d")]
fn write_local_transform_field<T>(
    world: &mut World,
    entity: Entity,
    field_offset: usize,
    value: T,
) -> bool {
    let tid = ComponentTypeId::of::<LocalTransform3D>();
    // SAFETY: ComponentTypeId resolves to the registered LocalTransform3D layout;
    // we hold exclusive `&mut World`.
    let base = match unsafe { world.get_component_ptr_mut_by_id(entity, tid) } {
        Some(p) => p,
        None => return false,
    };
    // SAFETY: `field_offset` originates from `core::mem::offset_of!` against
    // `LocalTransform3D`, so `base + field_offset` is in-bounds. `write_unaligned`
    // does not require `T`-alignment of the destination.
    unsafe {
        let dst = base.add(field_offset) as *mut T;
        core::ptr::write_unaligned(dst, value);
    }
    true
}

/// Write a `Vec3` position into the entity's transform, preferring the 2D
/// `LocalTransform2D` (writing the xy components) and falling back to the 3D
/// `LocalTransform3D`. Returns `false` if neither component is present.
fn write_position_field(world: &mut World, entity: Entity, value: Vec3) -> bool {
    #[cfg(feature = "dimension-2d")]
    {
        if write_local_transform2d_field(
            world,
            entity,
            core::mem::offset_of!(LocalTransform2D, position),
            value.truncate(),
        ) {
            return true;
        }
    }
    #[cfg(feature = "dimension-3d")]
    {
        write_local_transform_field::<Vec3>(
            world,
            entity,
            core::mem::offset_of!(LocalTransform3D, position),
            value,
        )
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
        if write_local_transform2d_field(
            world,
            entity,
            core::mem::offset_of!(LocalTransform2D, scale),
            value.truncate(),
        ) {
            return true;
        }
    }
    #[cfg(feature = "dimension-3d")]
    {
        write_local_transform_field::<Vec3>(
            world,
            entity,
            core::mem::offset_of!(LocalTransform3D, scale),
            value,
        )
    }
    #[cfg(not(feature = "dimension-3d"))]
    {
        let _ = (world, entity, value);
        false
    }
}

/// Write a `Vec2` field into the entity's `LocalTransform2D` when present.
/// Returns `false` if the entity has no 2D transform.
#[cfg(feature = "dimension-2d")]
fn write_local_transform2d_field(
    world: &mut World,
    entity: Entity,
    field_offset: usize,
    value: Vec2,
) -> bool {
    let tid = ComponentTypeId::of::<LocalTransform2D>();
    // SAFETY: ComponentTypeId resolves to the registered LocalTransform2D
    // layout; we hold exclusive `&mut World`.
    let base = match unsafe { world.get_component_ptr_mut_by_id(entity, tid) } {
        Some(p) => p,
        None => return false,
    };
    // SAFETY: `field_offset` originates from `offset_of!` against
    // `LocalTransform2D`, so `base + field_offset` is in-bounds.
    unsafe {
        let dst = base.add(field_offset) as *mut Vec2;
        core::ptr::write_unaligned(dst, value);
    }
    true
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
mod tests {
    use super::*;

    fn transform_2d() -> LocalTransform2D {
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    fn transform_3d() -> LocalTransform3D {
        LocalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    #[test]
    fn position_and_scale_write_the_2d_transform() {
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let e = world.spawn();
        world.add_component(e, transform_2d());

        let from = TweenValue {
            vec3_val: Vec3::ZERO,
        };
        let to = TweenValue {
            vec3_val: Vec3::new(1.0, 2.0, 3.0),
        };
        assert!(write_interpolated_value(
            &mut world,
            e,
            &TweenProperty::Position,
            &from,
            &to,
            1.0
        ));
        {
            let lt = world.get_component::<LocalTransform2D>(e).unwrap();
            assert!((lt.position.x - 1.0).abs() < 1e-6);
            assert!((lt.position.y - 2.0).abs() < 1e-6);
        }

        let sfrom = TweenValue {
            vec3_val: Vec3::ONE,
        };
        let sto = TweenValue {
            vec3_val: Vec3::splat(4.0),
        };
        assert!(write_interpolated_value(
            &mut world,
            e,
            &TweenProperty::Scale,
            &sfrom,
            &sto,
            1.0
        ));
        let lt = world.get_component::<LocalTransform2D>(e).unwrap();
        assert!((lt.scale.x - 4.0).abs() < 1e-6);
    }

    #[test]
    fn position_falls_back_to_3d_when_no_2d_present() {
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let e = world.spawn();
        world.add_component(e, transform_3d());

        let from = TweenValue {
            vec3_val: Vec3::ZERO,
        };
        let to = TweenValue {
            vec3_val: Vec3::new(5.0, 6.0, 7.0),
        };
        assert!(write_interpolated_value(
            &mut world,
            e,
            &TweenProperty::Position,
            &from,
            &to,
            1.0
        ));
        let lt = world.get_component::<LocalTransform3D>(e).unwrap();
        assert!((lt.position.z - 7.0).abs() < 1e-6);
    }

    #[test]
    fn float_and_color_on_missing_component_return_false() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let e = world.spawn(); // no components attached

        let tid = ComponentTypeId::of::<LocalTransform3D>();
        let f0 = TweenValue { f32_val: 0.0 };
        let f1 = TweenValue { f32_val: 1.0 };
        assert!(!write_interpolated_value(
            &mut world,
            e,
            &TweenProperty::Float {
                component_type: tid,
                byte_offset: 0,
            },
            &f0,
            &f1,
            0.5
        ));

        let c0 = TweenValue {
            vec4_val: Vec4::ZERO,
        };
        let c1 = TweenValue {
            vec4_val: Vec4::ONE,
        };
        assert!(!write_interpolated_value(
            &mut world,
            e,
            &TweenProperty::Color {
                component_type: tid,
                byte_offset: 0,
            },
            &c0,
            &c1,
            0.5
        ));
    }
}
