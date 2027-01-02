use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};
use std::f32::consts::PI;

use super::*;
use crate::{WaterKind, WaterSurface};

const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const DT: f32 = 0.02;

fn calm(kind: WaterKind) -> WaterSurface {
    WaterSurface {
        kind,
        wind_speed: 0.0,
        footprint: Vector2::splat(10.0),
        ..WaterSurface::default()
    }
}

/// Still water of `kind` resting at world height zero.
fn still_water(kind: WaterKind) -> Water {
    let mut surfaces = Water::default();
    surfaces.place([(Entity::new(1, 0), &calm(kind), Vec3::ZERO)], 0.0);
    surfaces
}

fn at_rest(position: Vec3, rotation: Quat) -> FloatingBody {
    FloatingBody {
        position,
        rotation,
        center_of_mass: position,
        velocity: Vec3::ZERO,
        angular_velocity: Vec3::ZERO,
        mass: 500.0,
    }
}

/// A wide, shallow box, which floats upright.
fn raft() -> Buoyancy {
    Buoyancy {
        size: Vector3::new(2.0, 0.5, 2.0),
        ..Buoyancy::default()
    }
}

fn total(pushes: &[WaterPush]) -> Vec3 {
    pushes.iter().map(|push| push.impulse).sum()
}

fn torque_about(pushes: &[WaterPush], pivot: Vec3) -> Vec3 {
    pushes.iter().map(|push| (push.point - pivot).cross(push.impulse)).sum()
}

fn assert_near(actual: Vec3, expected: Vec3) {
    assert!((actual - expected).length() < 1.0e-3, "{actual} is not {expected}");
}

/// The impulse of the water's weight over `volume` m^3 for one step.
fn lift_of(volume: f32) -> Vec3 {
    Vec3::new(0.0, 1000.0 * 9.81 * volume * DT, 0.0)
}

#[test]
fn the_default_buoyancy_is_valid() {
    assert_eq!(Buoyancy::default().validate_fields(), Ok(()));
    assert_eq!(Buoyancy::default().volume(), 1.0);
}

#[test]
fn every_field_out_of_range_is_refused() {
    let base = Buoyancy::default();
    for (field, buoyancy) in [
        (
            "center",
            Buoyancy {
                center: Vector3::new(0.0, f32::NAN, 0.0),
                ..base.clone()
            },
        ),
        (
            "size",
            Buoyancy {
                size: Vector3::new(1.0, 0.0, 1.0),
                ..base.clone()
            },
        ),
        (
            "size",
            Buoyancy {
                size: Vector3::new(f32::INFINITY, 1.0, 1.0),
                ..base.clone()
            },
        ),
        (
            "resolution",
            Buoyancy {
                resolution: 0,
                ..base.clone()
            },
        ),
        (
            "resolution",
            Buoyancy {
                resolution: MAX_BUOYANCY_RESOLUTION + 1,
                ..base.clone()
            },
        ),
        (
            "water_density",
            Buoyancy {
                water_density: -1.0,
                ..base.clone()
            },
        ),
        (
            "water_density",
            Buoyancy {
                water_density: f32::NAN,
                ..base.clone()
            },
        ),
        (
            "drag",
            Buoyancy {
                drag: -0.5,
                ..base.clone()
            },
        ),
        (
            "drag",
            Buoyancy {
                drag: f32::INFINITY,
                ..base.clone()
            },
        ),
    ] {
        let invalid = buoyancy.validate_fields().expect_err(field);
        assert_eq!(invalid.field, field);
        assert!(invalid.to_string().starts_with("Buoyancy "), "{invalid}");
    }
}

#[test]
fn the_serialized_form_defaults_missing_fields_and_is_validated() {
    let empty: Buoyancy = serde_json::from_str("{}").expect("an empty body loads");
    assert_eq!(empty, Buoyancy::default());

    let raft = raft();
    let text = serde_json::to_string(&raft).unwrap();
    assert_eq!(serde_json::from_str::<Buoyancy>(&text).unwrap(), raft);

    let error = serde_json::from_str::<Buoyancy>(r#"{ "resolution": 0 }"#)
        .expect_err("a body cut into no columns must not load");
    assert!(error.to_string().contains("resolution"), "{error}");
}

#[test]
fn a_submerged_body_is_lifted_by_the_weight_of_the_water_it_displaces() {
    let water = still_water(WaterKind::Ocean);
    let buoyancy = Buoyancy::default();
    let pushes = buoyancy.compute_pushes(&at_rest(Vec3::new(3.0, -5.0, 1.0), Quat::IDENTITY), &water, GRAVITY, DT);

    assert_eq!(pushes.len(), 4);
    assert_near(total(&pushes), lift_of(1.0));
    assert_near(torque_about(&pushes, Vec3::new(3.0, -5.0, 1.0)), Vec3::ZERO);
}

#[test]
fn a_body_half_in_the_water_is_lifted_by_half() {
    let water = still_water(WaterKind::Ocean);
    let pushes = raft().compute_pushes(&at_rest(Vec3::ZERO, Quat::IDENTITY), &water, GRAVITY, DT);

    assert_near(total(&pushes), lift_of(1.0));
    for push in &pushes {
        assert!((push.point.y + 0.125).abs() < 1.0e-6, "{}", push.point);
    }
}

#[test]
fn a_body_clear_of_the_water_is_not_pushed() {
    let water = still_water(WaterKind::Ocean);
    let pushes = raft().compute_pushes(&at_rest(Vec3::new(0.0, 3.0, 0.0), Quat::IDENTITY), &water, GRAVITY, DT);

    assert!(pushes.is_empty());
}

#[test]
fn there_is_no_water_beyond_a_lake() {
    let water = still_water(WaterKind::Lake);
    let body = |x| at_rest(Vec3::new(x, -1.0, 0.0), Quat::IDENTITY);

    assert!(raft().compute_pushes(&body(100.0), &water, GRAVITY, DT).is_empty());
    assert_near(
        total(&raft().compute_pushes(&body(0.0), &water, GRAVITY, DT)),
        lift_of(2.0),
    );
}

#[test]
fn a_heeled_raft_is_turned_back_upright() {
    let water = still_water(WaterKind::Ocean);
    for heel in [0.1f32, -0.2] {
        let pushes = raft().compute_pushes(&at_rest(Vec3::ZERO, Quat::from_rotation_z(heel)), &water, GRAVITY, DT);

        assert_near(total(&pushes), lift_of(1.0));
        let torque = torque_about(&pushes, Vec3::ZERO);
        assert!(torque.z * heel < 0.0, "heel {heel} gives torque {torque}");
    }
}

#[test]
fn an_upturned_body_displaces_as_much_water() {
    let water = still_water(WaterKind::Ocean);
    let buoyancy = Buoyancy {
        center: Vector3::new(0.0, 0.25, 0.0),
        ..raft()
    };
    let upright = buoyancy.compute_pushes(&at_rest(Vec3::new(0.0, -4.0, 0.0), Quat::IDENTITY), &water, GRAVITY, DT);
    let upturned = buoyancy.compute_pushes(
        &at_rest(Vec3::new(0.0, -4.0, 0.0), Quat::from_rotation_x(PI)),
        &water,
        GRAVITY,
        DT,
    );

    assert_near(total(&upright), lift_of(2.0));
    assert_near(total(&upturned), lift_of(2.0));
}

#[test]
fn the_water_slows_a_body_but_never_turns_it_back() {
    let water = still_water(WaterKind::Ocean);
    let moving = FloatingBody {
        velocity: Vec3::new(3.0, 0.0, 0.0),
        ..at_rest(Vec3::new(0.0, -5.0, 0.0), Quat::IDENTITY)
    };
    let drag_of = |drag| {
        let buoyancy = Buoyancy {
            drag,
            ..Buoyancy::default()
        };
        total(&buoyancy.compute_pushes(&moving, &water, GRAVITY, DT)).x
    };

    assert_eq!(drag_of(0.0), 0.0);
    let gentle = drag_of(1.0);
    let expected = -500.0 * 3.0 * (1.0 - (-DT).exp());
    assert!((gentle - expected).abs() < 1.0e-3, "{gentle} is not {expected}");
    let stopping = drag_of(1.0e6);
    assert!((stopping + 1500.0).abs() < 1.0e-2, "{stopping}");
}

#[test]
fn a_spinning_body_is_slowed_where_its_columns_move() {
    let water = still_water(WaterKind::Ocean);
    let spinning = FloatingBody {
        angular_velocity: Vec3::new(0.0, 2.0, 0.0),
        ..at_rest(Vec3::new(0.0, -5.0, 0.0), Quat::IDENTITY)
    };
    let pushes = Buoyancy::default().compute_pushes(&spinning, &water, GRAVITY, DT);

    let torque = torque_about(&pushes, spinning.center_of_mass);
    assert!(torque.y < 0.0, "{torque}");
    assert_near(total(&pushes), lift_of(1.0));
}

#[test]
fn without_gravity_still_water_does_not_push_a_body_at_rest() {
    let water = still_water(WaterKind::Ocean);
    let pushes = raft().compute_pushes(
        &at_rest(Vec3::new(0.0, -2.0, 0.0), Quat::IDENTITY),
        &water,
        Vec3::ZERO,
        DT,
    );

    assert_near(total(&pushes), Vec3::ZERO);
}

#[test]
fn a_refused_setter_keeps_the_box_it_had() {
    use acacia_core::Vector3;

    let mut buoyancy = crate::Buoyancy::default();
    let before = buoyancy.clone();
    for refused in [
        buoyancy.set_center(Vector3::new(f32::NAN, 0.0, 0.0)),
        buoyancy.set_size(Vector3::new(1.0, 0.0, 1.0)),
        buoyancy.set_resolution(0),
        buoyancy.set_resolution(crate::MAX_BUOYANCY_RESOLUTION + 1),
        buoyancy.set_water_density(-1.0),
        buoyancy.set_drag(-1.0),
    ] {
        assert!(refused.is_err());
    }
    assert_eq!(buoyancy, before);
    buoyancy.set_resolution(crate::MAX_BUOYANCY_RESOLUTION).unwrap();
    assert_eq!(buoyancy.resolution(), crate::MAX_BUOYANCY_RESOLUTION);
}
