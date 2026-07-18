//! TweenProperty write/interpolate tests (see spec 7f §4.2, §4.11, §10.1 item 4).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use acacia_core::ComponentTypeId;
use acacia_derive::Component;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_tween::pool::TweenValue;
use acacia_tween::property::{write_interpolated_value, TweenProperty};
use acacia_tween::registry::TweenRegistry;
use glam::{Quat, Vec3, Vec4};

const EPS: f32 = 1e-5;

fn vec3_close(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS && (a.z - b.z).abs() < EPS
}

fn vec4_close(a: Vec4, b: Vec4) -> bool {
    (a.x - b.x).abs() < EPS
        && (a.y - b.y).abs() < EPS
        && (a.z - b.z).abs() < EPS
        && (a.w - b.w).abs() < EPS
}

fn quat_close(a: Quat, b: Quat) -> bool {
    let [ax, ay, az, aw] = a.to_array();
    let [bx, by, bz, bw] = b.to_array();
    (ax - bx).abs() < EPS && (ay - by).abs() < EPS && (az - bz).abs() < EPS && (aw - bw).abs() < EPS
}

fn world_with_transform() -> World {
    let mut w = World::new();
    w.register_component::<LocalTransform3D>("LocalTransform3D");
    w
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
struct Health {
    value: f32,
    padding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
struct Tint {
    color: Vec4,
}

#[test]
fn position_lerps_to_target_at_t_05() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue {
        vec3_val: Vec3::ZERO,
    };
    let to = TweenValue {
        vec3_val: Vec3::new(10.0, 0.0, 0.0),
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    assert!(
        vec3_close(lt.position, Vec3::new(5.0, 0.0, 0.0)),
        "got {:?}",
        lt.position,
    );
}

#[test]
fn position_at_t_zero_equals_from() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue {
        vec3_val: Vec3::ZERO,
    };
    let to = TweenValue {
        vec3_val: Vec3::new(10.0, 0.0, 0.0),
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        0.0,
    ));
    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    assert!(vec3_close(lt.position, Vec3::ZERO), "got {:?}", lt.position);
}

#[test]
fn position_at_t_one_equals_to() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue {
        vec3_val: Vec3::ZERO,
    };
    let to = TweenValue {
        vec3_val: Vec3::new(10.0, 0.0, 0.0),
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        1.0,
    ));
    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    assert!(
        vec3_close(lt.position, Vec3::new(10.0, 0.0, 0.0)),
        "got {:?}",
        lt.position,
    );
}

#[test]
fn rotation_slerps_quaternions() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue {
        quat_val: Quat::IDENTITY,
    };
    let to = TweenValue {
        quat_val: Quat::from_rotation_y(FRAC_PI_2),
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Rotation,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    let expected = Quat::from_rotation_y(FRAC_PI_4);
    assert!(
        quat_close(lt.rotation, expected),
        "got {:?}, expected {:?}",
        lt.rotation,
        expected,
    );
}

#[test]
fn scale_lerps_vec3() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue {
        vec3_val: Vec3::ONE,
    };
    let to = TweenValue {
        vec3_val: Vec3::splat(3.0),
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Scale,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    assert!(vec3_close(lt.scale, Vec3::splat(2.0)), "got {:?}", lt.scale);
}

#[test]
fn uniform_scale_broadcasts_f32() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());

    let from = TweenValue { f32_val: 1.0 };
    let to = TweenValue { f32_val: 4.0 };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::UniformScale,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<LocalTransform3D>(e).unwrap();
    assert!(vec3_close(lt.scale, Vec3::splat(2.5)), "got {:?}", lt.scale);
}

#[test]
fn float_writes_at_byte_offset() {
    let mut world = World::new();
    world.register_component::<Health>("Health");
    let e = world.spawn();
    world.add_component(
        e,
        Health {
            value: 100.0,
            padding: 0,
        },
    );

    let from = TweenValue { f32_val: 100.0 };
    let to = TweenValue { f32_val: 0.0 };
    let prop = TweenProperty::Float {
        component_type: ComponentTypeId::of::<Health>(),
        byte_offset: core::mem::offset_of!(Health, value) as u32,
    };
    assert!(write_interpolated_value(
        &mut world, e, &prop, &from, &to, 0.5
    ));

    let h = world.get_component::<Health>(e).unwrap();
    assert!((h.value - 50.0).abs() < EPS, "value = {}", h.value);
    assert_eq!(h.padding, 0, "padding must be untouched");
}

#[test]
fn color_writes_at_byte_offset() {
    let mut world = World::new();
    world.register_component::<Tint>("Tint");
    let e = world.spawn();
    world.add_component(
        e,
        Tint {
            color: Vec4::new(1.0, 0.0, 0.0, 1.0),
        },
    );

    let red = Vec4::new(1.0, 0.0, 0.0, 1.0);
    let blue = Vec4::new(0.0, 0.0, 1.0, 1.0);
    let from = TweenValue { vec4_val: red };
    let to = TweenValue { vec4_val: blue };
    let prop = TweenProperty::Color {
        component_type: ComponentTypeId::of::<Tint>(),
        byte_offset: core::mem::offset_of!(Tint, color) as u32,
    };
    assert!(write_interpolated_value(
        &mut world, e, &prop, &from, &to, 0.5
    ));

    let t = world.get_component::<Tint>(e).unwrap();
    let expected = Vec4::new(0.5, 0.0, 0.5, 1.0);
    assert!(
        vec4_close(t.color, expected),
        "got {:?}, expected {:?}",
        t.color,
        expected,
    );
}

#[test]
fn dead_entity_returns_false() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::identity());
    assert!(world.despawn(e));

    let from = TweenValue {
        vec3_val: Vec3::ZERO,
    };
    let to = TweenValue {
        vec3_val: Vec3::new(1.0, 2.0, 3.0),
    };
    let ok = write_interpolated_value(&mut world, e, &TweenProperty::Position, &from, &to, 0.5);
    assert!(!ok, "dead entity must return false");
}

#[test]
fn registry_round_trip() {
    let mut reg = TweenRegistry::default();
    let health_tid = ComponentTypeId::of::<Health>();
    let tint_tid = ComponentTypeId::of::<Tint>();

    reg.register_float(health_tid, 0, "Health.value");
    assert_eq!(reg.get_float_name(health_tid, 0), Some("Health.value"));
    assert_eq!(reg.float_bindings().count(), 1);

    reg.register_color(tint_tid, 0, "Tint.color");
    assert_eq!(reg.get_color_name(tint_tid, 0), Some("Tint.color"));
    assert_eq!(reg.color_bindings().count(), 1);

    // Distinct iterators.
    let floats: Vec<_> = reg.float_bindings().collect();
    let colors: Vec<_> = reg.color_bindings().collect();
    assert_eq!(floats, vec![(health_tid, 0u32, "Health.value")]);
    assert_eq!(colors, vec![(tint_tid, 0u32, "Tint.color")]);

    // Last-write-wins for duplicate (type, offset).
    reg.register_float(health_tid, 0, "Health.value.updated");
    assert_eq!(
        reg.get_float_name(health_tid, 0),
        Some("Health.value.updated")
    );
    assert_eq!(reg.float_bindings().count(), 1);
}
