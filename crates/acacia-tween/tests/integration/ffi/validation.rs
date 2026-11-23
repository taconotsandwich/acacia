use super::*;
use acacia_tween::ffi::acacia_tween_advance;

#[test]
fn malformed_times_values_and_types_never_claim_native_ownership() {
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        for mutate in [
            |v: &mut serde_json::Value| {
                v["nodes"][0]["duration"] = (-1).into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["settings"]["delay"] = (-1).into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["settings"]["time_scale"] = (-1).into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["duration"] = 0.into();
                v["nodes"][0]["settings"]["cycles"] = 0.into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["value_kind"] = 99.into();
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["to"] = serde_json::Value::Null;
            },
            |v: &mut serde_json::Value| {
                v["nodes"][0]["callback"] = 10.into();
            },
        ] {
            let mut wire = position(entity);
            mutate(&mut wire);
            assert!(Lease::play(&wire, 1).is_err());
            assert_eq!(
                scope.with_mut(|world| world.resource::<TweenRuntime>().active_count()),
                0
            );
        }
        let lease = Lease::play(&position(entity), 1).unwrap();
        for dt in [f64::NAN, f64::INFINITY, -1.0] {
            assert_eq!(acacia_tween_advance(dt, 2, 0), StatusCode::InvalidArgument);
            assert_eq!(lease.control(5, dt), StatusCode::InvalidArgument);
            assert_eq!(lease.control(6, dt), StatusCode::InvalidArgument);
        }
        assert_eq!(lease.snapshot().elapsed, 0.0);
        assert_eq!(lease.control(6, f64::MAX), StatusCode::InvalidArgument);
        assert_eq!(lease.control(6, 0.1), StatusCode::Ok);
        assert_eq!(lease.snapshot().time_scale, f64::from(0.1f32));
    })
    .unwrap();
}

#[test]
fn explicit_quaternion_start_keeps_w_and_normalizes_without_overflow() {
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        let mut wire = position(entity);
        wire["nodes"][0]["target"]["transform"] = 3.into();
        wire["nodes"][0]["value_kind"] = 4.into();
        wire["nodes"][0]["from"] = serde_json::json!([0, 0, 0, f32::MAX]);
        wire["nodes"][0]["to"] = serde_json::json!([0, 0, 0, 1]);
        let lease = Lease::play(&wire, 1).unwrap();
        assert_eq!(lease.control(5, 0.0), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(|world| world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .rotation),
            glam::Quat::IDENTITY
        );
        wire["nodes"][0]["from"] = serde_json::json!([0, 0, 0, 0]);
        assert!(Lease::play(&wire, 2).is_err());
        assert_eq!(
            scope.with_mut(|world| world.resource::<TweenRuntime>().active_count()),
            1
        );
    })
    .unwrap();
}
#[test]
fn repeat_wire_rejects_half_round_trips_and_out_of_range_iteration_counts() {
    let mut world = make_world(4);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    enter_world(&mut world, |_scope| {
        for (mode, legs) in [
            (1, 1_u64),
            (2, 3),
            (0, u32::MAX as u64 + 1),
            (3, u32::MAX as u64 + 1),
        ] {
            let mut wire = position(entity);
            wire["nodes"][0]["settings"]["cycle_mode"] = serde_json::json!(mode);
            wire["nodes"][0]["settings"]["cycles"] = serde_json::json!(legs);
            assert!(matches!(
                Lease::play(&wire, 70),
                Err(StatusCode::InvalidArgument)
            ));
        }
    })
    .unwrap();
}
#[test]
fn native_effect_wire_validates_type_and_parameters() {
    let mut world = make_world(8);
    let e = world.spawn();
    world.add_component(e, LocalTransform3D::default());
    enter_world(&mut world, |scope| {
        let mut wire = position(e);
        wire["nodes"][0]["to"] = serde_json::json!([2, 0, 0, 0]);
        wire["nodes"][0]["effect"] = serde_json::json!({"kind":1,"frequency":1,"damping":0});
        let lease = Lease::play(&wire, 90).unwrap();
        assert_eq!(lease.control(5, 0.25), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(|world| world
                .get_component::<LocalTransform3D>(e)
                .unwrap()
                .position
                .x),
            1.5
        );
        assert_eq!(lease.control(4, 0.), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(|world| world
                .get_component::<LocalTransform3D>(e)
                .unwrap()
                .position
                .x),
            0.
        );
        for effect in [
            serde_json::json!({"kind":1,"frequency":0,"damping":0}),
            serde_json::json!({"kind":1,"frequency":1,"damping":-1}),
            serde_json::json!({"kind":0,"frequency":1,"damping":0}),
            serde_json::json!({"kind":1,"frequency":1,"damping":0,"seed":1}),
        ] {
            wire["nodes"][0]["effect"] = effect;
            assert!(matches!(
                Lease::play(&wire, 91),
                Err(StatusCode::InvalidArgument)
            ));
        }
        wire["nodes"][0]["effect"] = serde_json::json!({"kind":1,"frequency":1,"damping":0});
        wire["nodes"][0]["value_kind"] = serde_json::json!(4);
        wire["nodes"][0]["target"] = serde_json::json!({"entity":ffi_entity(e).0,"transform":3});
        wire["nodes"][0]["to"] = serde_json::json!([0, 0, 0, 1]);
        assert!(matches!(
            Lease::play(&wire, 91),
            Err(StatusCode::InvalidArgument)
        ));
    })
    .unwrap();
}
