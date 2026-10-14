use super::*;
use acacia_tween::ffi::acacia_tween_advance;

#[test]
fn malformed_times_values_and_types_never_claim_native_ownership() {
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _guard = enter(&mut world);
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
        assert_eq!(world.resource::<TweenRuntime>().active_count(), 0);
    }
    let lease = Lease::play(&position(entity), 1).unwrap();
    for dt in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(acacia_tween_advance(dt, 2, 0), StatusCode::InvalidArgument);
        assert_eq!(lease.control(5, dt), StatusCode::InvalidArgument);
        assert_eq!(lease.control(6, dt), StatusCode::InvalidArgument);
    }
    assert_eq!(lease.snapshot().elapsed, 0.0);
}

#[test]
fn explicit_quaternion_start_keeps_w_and_normalizes_without_overflow() {
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _guard = enter(&mut world);
    let mut wire = position(entity);
    wire["nodes"][0]["target"]["transform"] = 3.into();
    wire["nodes"][0]["value_kind"] = 4.into();
    wire["nodes"][0]["from"] = serde_json::json!([0, 0, 0, f32::MAX]);
    wire["nodes"][0]["to"] = serde_json::json!([0, 0, 0, 1]);
    let lease = Lease::play(&wire, 1).unwrap();
    assert_eq!(lease.control(5, 0.0), StatusCode::Ok);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .rotation,
        glam::Quat::IDENTITY
    );
    wire["nodes"][0]["from"] = serde_json::json!([0, 0, 0, 0]);
    assert!(Lease::play(&wire, 2).is_err());
    assert_eq!(world.resource::<TweenRuntime>().active_count(), 1);
}
