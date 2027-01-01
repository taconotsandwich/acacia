//! TweenProperty write/interpolate tests.

use std::alloc::Layout;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use acacia_derive::Component;
use acacia_ecs::transform3d::Transform3D;
use acacia_ecs::world::World;
use acacia_tween::registry::TweenRegistry;
use acacia_value::Value;
mod sample;
use acacia_core::{ComponentTypeId, Quaternion, Vector3, Vector4};
use sample::{TweenProperty, write_interpolated_value};

const EPS: f32 = 1e-5;

fn vec3_close(a: Vector3, b: Vector3) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS && (a.z - b.z).abs() < EPS
}

fn vec4_close(a: Vector4, b: Vector4) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS && (a.z - b.z).abs() < EPS && (a.w - b.w).abs() < EPS
}

fn quat_close(a: Quaternion, b: Quaternion) -> bool {
    let [ax, ay, az, aw] = a.to_array();
    let [bx, by, bz, bw] = b.to_array();
    (ax - bx).abs() < EPS && (ay - by).abs() < EPS && (az - bz).abs() < EPS && (aw - bw).abs() < EPS
}

fn world_with_transform() -> World {
    let mut w = World::new();
    w.register_component::<Transform3D>("Transform3D");
    w
}

fn register_byte_component(world: &mut World, size: usize, name: &'static str) -> ComponentTypeId {
    let type_id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(type_id, Layout::from_size_align(size, 4).unwrap(), None, None, name);
    type_id
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
struct Health {
    value: f32,
    padding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component)]
struct Tint {
    color: Vector4,
}

#[test]
fn position_lerps_to_target_at_t_05() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::Vec3(Vector3::ZERO);
    let to = Value::Vec3(Vector3::new(10.0, 0.0, 0.0));
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<Transform3D>(e).unwrap();
    assert!(
        vec3_close(lt.local_position(), Vector3::new(5.0, 0.0, 0.0)),
        "got {:?}",
        lt.local_position(),
    );
}

#[test]
fn position_at_t_zero_equals_from() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::Vec3(Vector3::ZERO);
    let to = Value::Vec3(Vector3::new(10.0, 0.0, 0.0));
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        0.0,
    ));
    let lt = world.get_component::<Transform3D>(e).unwrap();
    assert!(
        vec3_close(lt.local_position(), Vector3::ZERO),
        "got {:?}",
        lt.local_position()
    );
}

#[test]
fn position_at_t_one_equals_to() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::Vec3(Vector3::ZERO);
    let to = Value::Vec3(Vector3::new(10.0, 0.0, 0.0));
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &from,
        &to,
        1.0,
    ));
    let lt = world.get_component::<Transform3D>(e).unwrap();
    assert!(
        vec3_close(lt.local_position(), Vector3::new(10.0, 0.0, 0.0)),
        "got {:?}",
        lt.local_position(),
    );
}

#[test]
fn rotation_slerps_quaternions() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::Quat(Quaternion::IDENTITY);
    let to = Value::Quat(Quaternion::create_from_axis_angle(Vector3::UNIT_Y, FRAC_PI_2));
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Rotation,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<Transform3D>(e).unwrap();
    let expected = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, FRAC_PI_4);
    assert!(
        quat_close(lt.local_rotation(), expected),
        "got {:?}, expected {:?}",
        lt.local_rotation(),
        expected,
    );
}

#[test]
fn scale_lerps_vec3() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::Vec3(Vector3::ONE);
    let to = Value::Vec3(Vector3::splat(3.0));
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Scale,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<Transform3D>(e).unwrap();
    assert!(
        vec3_close(lt.local_scale(), Vector3::splat(2.0)),
        "got {:?}",
        lt.local_scale()
    );
}

#[test]
fn uniform_scale_broadcasts_f32() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    let from = Value::from_f32(1.0);
    let to = Value::from_f32(4.0);
    assert!(write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::UniformScale,
        &from,
        &to,
        0.5,
    ));

    let lt = world.get_component::<Transform3D>(e).unwrap();
    assert!(
        vec3_close(lt.local_scale(), Vector3::splat(2.5)),
        "got {:?}",
        lt.local_scale()
    );
}

#[test]
fn float_writes_at_byte_offset() {
    let mut world = World::new();
    let type_id = register_byte_component(&mut world, 8, "DynamicHealth");
    acacia_tween::engine::binding_register::<f32>(&mut world, type_id, "value", 0).unwrap();
    let e = world.spawn();
    let mut initial = [0; 8];
    initial[..4].copy_from_slice(&100.0f32.to_ne_bytes());
    world.add_component_by_id(e, type_id, &initial).unwrap();

    let from = Value::from_f32(100.0);
    let to = Value::from_f32(0.0);
    let prop = TweenProperty::Float {
        component_type: type_id,
        byte_offset: 0,
    };
    assert!(write_interpolated_value(&mut world, e, &prop, &from, &to, 0.5));

    let bytes = world.get_component_bytes_by_id(e, type_id).unwrap();
    let value = f32::from_ne_bytes(bytes[..4].try_into().unwrap());
    assert!((value - 50.0).abs() < EPS, "value = {value}");
    assert_eq!(&bytes[4..], &[0; 4], "padding must be untouched");
}

#[test]
fn color_writes_at_byte_offset() {
    let mut world = World::new();
    let type_id = register_byte_component(&mut world, 16, "DynamicTint");
    acacia_tween::engine::binding_register::<Vector4>(&mut world, type_id, "color", 0).unwrap();
    let e = world.spawn();

    let red = Vector4::new(1.0, 0.0, 0.0, 1.0);
    let blue = Vector4::new(0.0, 0.0, 1.0, 1.0);
    let initial: Vec<u8> = red.to_array().into_iter().flat_map(f32::to_ne_bytes).collect();
    world.add_component_by_id(e, type_id, &initial).unwrap();
    let from = Value::Vec4(red);
    let to = Value::Vec4(blue);
    let prop = TweenProperty::Color {
        component_type: type_id,
        byte_offset: 0,
    };
    assert!(write_interpolated_value(&mut world, e, &prop, &from, &to, 0.5));

    let bytes = world.get_component_bytes_by_id(e, type_id).unwrap();
    let mut color = [0.0; 4];
    for (value, chunk) in color.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *value = f32::from_ne_bytes(*chunk);
    }
    let expected = Vector4::new(0.5, 0.0, 0.5, 1.0);
    assert!(
        vec4_close(Vector4::from_array(color), expected),
        "got {:?}, expected {:?}",
        color,
        expected,
    );
}

#[test]
fn float_write_against_byte_registered_dynamic_id_round_trips() {
    let mut world = World::new();
    let type_id = register_byte_component(&mut world, 12, "DynamicFloatField");
    acacia_tween::engine::binding_register::<f32>(&mut world, type_id, "value", 4).unwrap();
    let e = world.spawn();
    world.add_component_by_id(e, type_id, &[0; 12]).unwrap();

    let property = TweenProperty::Float {
        component_type: type_id,
        byte_offset: 4,
    };
    assert!(write_interpolated_value(
        &mut world,
        e,
        &property,
        &Value::from_f32(2.0),
        &Value::from_f32(6.0),
        0.5,
    ));

    let bytes = world.get_component_bytes_by_id(e, type_id).unwrap();
    assert_eq!(&bytes[..4], &[0; 4]);
    assert_eq!(f32::from_ne_bytes(bytes[4..8].try_into().unwrap()), 4.0);
    assert_eq!(&bytes[8..], &[0; 4]);
}

#[test]
fn float_write_aimed_at_present_typed_component_returns_false() {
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

    let property = TweenProperty::Float {
        component_type: ComponentTypeId::of::<Health>(),
        byte_offset: core::mem::offset_of!(Health, value) as u32,
    };
    assert!(!write_interpolated_value(
        &mut world,
        e,
        &property,
        &Value::from_f32(100.0),
        &Value::from_f32(0.0),
        0.5,
    ));
    assert_eq!(world.get_component::<Health>(e).unwrap().value, 100.0);
}

#[test]
fn float_write_out_of_bounds_returns_false() {
    let mut world = World::new();
    let type_id = register_byte_component(&mut world, 8, "DynamicShortField");
    let e = world.spawn();
    world.add_component_by_id(e, type_id, &[0; 8]).unwrap();

    let property = TweenProperty::Float {
        component_type: type_id,
        byte_offset: 5,
    };
    assert!(!write_interpolated_value(
        &mut world,
        e,
        &property,
        &Value::from_f32(0.0),
        &Value::from_f32(1.0),
        0.5,
    ));
}

#[test]
fn property_variant_mismatch_returns_false() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());

    assert!(!write_interpolated_value(
        &mut world,
        e,
        &TweenProperty::Position,
        &Value::from_f32(0.0),
        &Value::from_f32(1.0),
        0.5,
    ));
}

#[test]
fn dead_entity_returns_false() {
    let mut world = world_with_transform();
    let e = world.spawn();
    world.add_component(e, Transform3D::identity());
    assert!(world.despawn(e));

    let from = Value::Vec3(Vector3::ZERO);
    let to = Value::Vec3(Vector3::new(1.0, 2.0, 3.0));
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
    assert_eq!(reg.get_float_name(health_tid, 0), Some("Health.value.updated"));
    assert_eq!(reg.float_bindings().count(), 1);
}
