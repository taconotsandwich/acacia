use super::*;
use glam::{Vec2, Vec4};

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

    let from = TweenValue::Vec3(Vec3::ZERO);
    let to = TweenValue::Vec3(Vec3::new(1.0, 2.0, 3.0));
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

    let sfrom = TweenValue::Vec3(Vec3::ONE);
    let sto = TweenValue::Vec3(Vec3::splat(4.0));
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

    let from = TweenValue::Vec3(Vec3::ZERO);
    let to = TweenValue::Vec3(Vec3::new(5.0, 6.0, 7.0));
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
    let f0 = TweenValue::F32(0.0);
    let f1 = TweenValue::F32(1.0);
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

    let c0 = TweenValue::Vec4(Vec4::ZERO);
    let c1 = TweenValue::Vec4(Vec4::ONE);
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
