use alloc::{
    string::{String, ToString},
    vec,
};
use core::f32::consts::FRAC_PI_2;

use acacia_core::{AssetId, Color};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::{Length, LengthUnit, Value, ValueShape, blend_color, interpolate, slerp_quat};

#[test]
fn shape_catalog_and_defaults_cover_all_canonical_shapes() {
    assert_eq!(ValueShape::ALL.len(), 13);
    for shape in ValueShape::ALL {
        let value = Value::default_for(shape);
        assert_eq!(value.shape(), shape);
        assert!(value.is_finite());
        assert!(value.is_valid());
        assert_ne!(shape.is_continuous(), shape.is_discrete());
    }
}

#[test]
fn f32_f64_and_int_promotions_preserve_exact_values_and_check_bounds() {
    let f32_src = 0.375_f32;
    let promoted = Value::from_f32(f32_src);
    assert_eq!(promoted.shape(), ValueShape::Float);
    assert_eq!(promoted.as_finite_f32(), Some(f32_src));
    assert_eq!(promoted.as_f64(), Some(f64::from(f32_src)));

    let large_f64 = Value::Float(1e100);
    assert!(large_f64.is_finite());
    assert_eq!(large_f64.as_f64(), Some(1e100));
    assert_eq!(large_f64.as_finite_f32(), None);

    assert_eq!(Value::Float(f64::NAN).as_finite_f32(), None);
    assert!(!Value::Float(f64::INFINITY).is_finite());

    let negative = Value::from_i32(-42);
    assert_eq!(negative.as_i32(), Some(-42));
    assert_eq!(negative.as_u32(), None);

    let big_int = Value::Int(i64::from(i32::MAX) + 1);
    assert_eq!(big_int.as_i32(), None);
    assert_eq!(big_int.as_u32(), Some(i32::MAX as u32 + 1));
}

#[test]
fn validity_rejects_out_of_range_colors_and_degenerate_quaternions() {
    assert!(!Value::Color(Color::new(-0.05, 0.5, 0.5, 1.0)).is_valid());
    assert!(!Value::Color(Color::new(0.5, 1.2, 0.5, 1.0)).is_valid());
    assert!(Value::Color(Color::new(0.5, 1.2, 0.5, 1.0)).is_finite());
    assert!(!Value::Quat(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)).is_valid());
    assert!(Value::Quat(Quat::from_xyzw(0.0, 2.0, 0.0, 0.0)).is_valid());
}

#[test]
fn continuous_lerp_preserves_exact_endpoints_and_interpolates_midpoints() {
    assert_eq!(
        interpolate(&Value::Float(2.0), &Value::Float(10.0), 0.25),
        Value::Float(4.0)
    );
    assert_eq!(
        interpolate(
            &Value::Vec2(Vec2::new(1.0, 2.0)),
            &Value::Vec2(Vec2::new(5.0, 6.0)),
            0.5
        ),
        Value::Vec2(Vec2::new(3.0, 4.0))
    );
    assert_eq!(
        interpolate(&Value::Vec3(Vec3::ZERO), &Value::Vec3(Vec3::new(2.0, 4.0, 6.0)), 0.5),
        Value::Vec3(Vec3::new(1.0, 2.0, 3.0))
    );
    assert_eq!(
        interpolate(
            &Value::Vec4(Vec4::ZERO),
            &Value::Vec4(Vec4::new(4.0, 8.0, 12.0, 16.0)),
            0.25
        ),
        Value::Vec4(Vec4::new(1.0, 2.0, 3.0, 4.0))
    );
    assert_eq!(
        interpolate(&Value::Length(Length::px(10.0)), &Value::Length(Length::px(30.0)), 0.5),
        Value::Length(Length::px(20.0))
    );
}

#[test]
fn color_interpolation_uses_linear_light_and_exact_endpoints() {
    let black = Color::BLACK;
    let white = Color::WHITE;
    assert_eq!(blend_color(black, white, 0.0), black);
    assert_eq!(blend_color(black, white, 1.0), white);

    let mid = match interpolate(&Value::Color(black), &Value::Color(white), 0.5) {
        Value::Color(color) => color,
        other => panic!("expected color, got {other:?}"),
    };
    let linear_mid = mid.to_linear();
    assert!((linear_mid.x - 0.5).abs() < 1e-4, "linear mid x={}", linear_mid.x);
    assert!((linear_mid.y - 0.5).abs() < 1e-4, "linear mid y={}", linear_mid.y);
    assert!((linear_mid.z - 0.5).abs() < 1e-4, "linear mid z={}", linear_mid.z);
    assert!((mid.r - 0.735_356_9).abs() < 1e-4, "srgb mid r={}", mid.r);
    assert_eq!(mid.a, 1.0);
}

#[test]
fn quat_slerp_takes_shortest_arc_across_hemispheres() {
    let a = Quat::IDENTITY;
    let b_pos = Quat::from_rotation_y(FRAC_PI_2);
    let b_neg = -b_pos;
    let q = slerp_quat(a, b_neg, 0.5);
    let expected = Quat::from_rotation_y(FRAC_PI_2 * 0.5);
    assert!(q.dot(expected).abs() > 0.9999);

    let zero = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert_eq!(slerp_quat(zero, b_pos, 0.25), zero);
    assert_eq!(slerp_quat(zero, b_pos, 0.75), b_pos);
}

#[test]
fn discrete_shapes_unit_mismatches_and_shape_mismatches_step_at_half() {
    let asset_a = AssetId::from_stable_name("a");
    let asset_b = AssetId::from_stable_name("b");
    let pairs = [
        (Value::Bool(false), Value::Bool(true)),
        (Value::Int(1), Value::Int(9)),
        (Value::Asset(asset_a), Value::Asset(asset_b)),
        (Value::Id(10), Value::Id(20)),
        (Value::String(String::from("a")), Value::String(String::from("b"))),
        (
            Value::List(vec![Value::Int(1)]),
            Value::List(vec![Value::Int(2), Value::Int(3)]),
        ),
        (
            Value::Length(Length::new(10.0, LengthUnit::Px)),
            Value::Length(Length::new(50.0, LengthUnit::Percent)),
        ),
        (Value::Int(7), Value::Float(9.0)),
    ];

    for (a, b) in pairs {
        assert_eq!(a.interpolate(&b, 0.0), a);
        assert_eq!(a.interpolate(&b, 0.49), a);
        assert_eq!(a.interpolate(&b, 0.5), b);
        assert_eq!(a.interpolate(&b, 1.0), b);
    }
}

#[test]
fn serde_round_trips_all_shapes_through_json() {
    let values = Value::List(vec![
        Value::Bool(true),
        Value::Int(-7),
        Value::Float(3.5),
        Value::Vec2(Vec2::new(1.0, 2.0)),
        Value::Vec3(Vec3::new(1.0, 2.0, 3.0)),
        Value::Vec4(Vec4::new(1.0, 2.0, 3.0, 4.0)),
        Value::Quat(Quat::from_rotation_z(0.5)),
        Value::Color(Color::new(0.25, 0.5, 0.75, 1.0)),
        Value::Length(Length::percent(62.5)),
        Value::Asset(AssetId::from_stable_name("asset")),
        Value::Id(99),
        Value::String(String::from("hello")),
    ]);

    let encoded = serde_json::to_string(&values).expect("serialize");
    let decoded: Value = serde_json::from_str(&encoded).expect("deserialize");
    assert_eq!(decoded, values);
}

#[test]
fn shape_and_unit_names_match_their_serde_names_and_display() {
    for shape in ValueShape::ALL {
        let serde_name = serde_json::to_value(shape).expect("serialize shape");
        assert_eq!(serde_name, serde_json::Value::from(shape.as_str()), "{shape:?}");
        assert_eq!(shape.to_string(), shape.as_str());
    }
    assert_eq!(ValueShape::Vec2.as_str(), "vec2");
    for (unit, name) in [(LengthUnit::Px, "px"), (LengthUnit::Percent, "percent")] {
        assert_eq!(unit.as_str(), name);
        assert_eq!(unit.to_string(), name);
        assert_eq!(
            serde_json::to_value(unit).expect("serialize unit"),
            serde_json::Value::from(name)
        );
    }
}

#[test]
fn length_constructors_keep_value_and_unit() {
    let px = Length::px(4.0);
    assert_eq!((px.value, px.unit), (4.0, LengthUnit::Px));
    let percent = Length::percent(62.5);
    assert_eq!((percent.value, percent.unit), (62.5, LengthUnit::Percent));
    assert!(percent.is_finite());
    assert!(!Length::px(f32::NAN).is_finite());
}

#[test]
fn accessors_return_only_their_own_shape_payload() {
    let asset = AssetId::from_stable_name("asset");
    let quat = Quat::from_rotation_z(0.5);
    let color = Color::new(0.25, 0.5, 0.75, 1.0);
    let samples = [
        Value::Bool(true),
        Value::Int(-7),
        Value::Float(2.5),
        Value::Vec2(Vec2::new(1.0, 2.0)),
        Value::Vec3(Vec3::new(1.0, 2.0, 3.0)),
        Value::Vec4(Vec4::new(1.0, 2.0, 3.0, 4.0)),
        Value::Quat(quat),
        Value::Color(color),
        Value::Length(Length::percent(62.5)),
        Value::Asset(asset),
        Value::Id(99),
        Value::String(String::from("hello")),
        Value::List(vec![Value::Int(1)]),
    ];
    for (index, value) in samples.iter().enumerate() {
        assert_eq!(value.shape(), ValueShape::ALL[index]);
        assert_eq!(value.as_bool(), (index == 0).then_some(true));
        assert_eq!(value.as_int(), (index == 1).then_some(-7));
        assert_eq!(value.as_i32(), (index == 1).then_some(-7));
        assert_eq!(value.as_u32(), None);
        assert_eq!(value.as_f64(), (index == 2).then_some(2.5));
        assert_eq!(value.as_f32(), (index == 2).then_some(2.5));
        assert_eq!(value.as_finite_f32(), (index == 2).then_some(2.5));
        assert_eq!(value.as_vec2(), (index == 3).then_some(Vec2::new(1.0, 2.0)));
        assert_eq!(value.as_vec3(), (index == 4).then_some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(value.as_vec4(), (index == 5).then_some(Vec4::new(1.0, 2.0, 3.0, 4.0)));
        assert_eq!(value.as_quat(), (index == 6).then_some(quat));
        assert_eq!(value.as_color(), (index == 7).then_some(color));
        assert_eq!(value.as_length(), (index == 8).then_some(Length::percent(62.5)));
        assert_eq!(value.as_asset(), (index == 9).then_some(asset));
        assert_eq!(value.as_id(), (index == 10).then_some(99));
        assert_eq!(value.as_str(), (index == 11).then_some("hello"));
        assert_eq!(value.as_list(), (index == 12).then_some(&[Value::Int(1)][..]));
    }
    assert_eq!(Value::Int(7).as_u32(), Some(7));
}

#[test]
fn list_validity_checks_every_item_against_its_shape_rules() {
    let out_of_range = Value::Color(Color::new(0.5, 1.2, 0.5, 1.0));
    let nested = Value::List(vec![Value::Int(1), Value::List(vec![out_of_range])]);
    assert!(nested.is_finite());
    assert!(!nested.is_valid());
    let zero_quat = Value::List(vec![Value::Quat(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0))]);
    assert!(zero_quat.is_finite());
    assert!(!zero_quat.is_valid());
    assert!(Value::List(vec![Value::Color(Color::WHITE), Value::Quat(Quat::IDENTITY)]).is_valid());
}

#[test]
fn quat_validity_needs_length_squared_above_the_threshold() {
    let at_threshold = Quat::from_xyzw(1e-6, 0.0, 0.0, 0.0);
    assert_eq!(at_threshold.length_squared(), 1e-12);
    assert!(!Value::Quat(at_threshold).is_valid());
    assert!(Value::Quat(Quat::from_xyzw(2e-6, 0.0, 0.0, 0.0)).is_valid());
    assert!(!Value::Quat(Quat::from_xyzw(f32::INFINITY, 0.0, 0.0, 0.0)).is_valid());
}

#[test]
fn interpolate_slerps_quaternion_values() {
    let a = Quat::IDENTITY;
    let b = Quat::from_rotation_y(FRAC_PI_2);
    let blended = interpolate(&Value::Quat(a), &Value::Quat(b), 0.25)
        .as_quat()
        .expect("quat blend stays a quat");
    let expected = Quat::from_rotation_y(FRAC_PI_2 * 0.25);
    assert!(blended.dot(expected).abs() > 0.9999, "blended={blended:?}");
}
