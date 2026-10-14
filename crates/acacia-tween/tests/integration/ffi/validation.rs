use super::*;
use acacia_tween::ffi::{acacia_tween_create_rotation, acacia_tween_set_delay};
use acacia_tween::ffi::{acacia_tween_set_from, acacia_tween_set_from_typed};
use acacia_tween::{TweenValue, TweenValueKind};

#[test]
fn direct_creation_rejects_invalid_durations_and_values_without_allocating() {
    let mut world = make_world(8);
    let entity = spawn_with_transform(&mut world);
    let _guard = enter(&mut world);
    let (mut index, mut generation) = (u32::MAX, u32::MAX);
    for duration in [-1.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(
            acacia_tween_create_position(
                ffi_entity(entity),
                1.0,
                2.0,
                3.0,
                duration,
                &mut index,
                &mut generation
            ),
            StatusCode::InvalidArgument
        );
    }
    for value in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(
            acacia_tween_create_position(
                ffi_entity(entity),
                value,
                2.0,
                3.0,
                1.0,
                &mut index,
                &mut generation
            ),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_tween_create_rotation(
            ffi_entity(entity),
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            &mut index,
            &mut generation
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!((index, generation), (u32::MAX, u32::MAX));
    assert_eq!(world.resource::<TweenPool>().live_count(), 0);
}

#[test]
fn direct_delay_rejects_nonfinite_or_negative_time_without_mutation() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (_, id) = super::lifecycle::create(&mut world, 0);
    assert_eq!(
        acacia_tween_set_delay(id.index, id.generation, 2.0),
        StatusCode::Ok
    );
    for delay in [-1.0, f32::INFINITY, f32::NAN] {
        assert_eq!(
            acacia_tween_set_delay(id.index, id.generation, delay),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(world.resource::<TweenPool>().get(id).unwrap().delay, 2.0);
}

#[test]
fn typed_start_values_reject_mismatches_without_changing_the_start() {
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (entity, id) = super::lifecycle::create(&mut world, 0);
    assert_eq!(
        acacia_tween_set_from_typed(
            id.index,
            id.generation,
            TweenValueKind::Vector3 as u8,
            2.0,
            3.0,
            4.0,
            0.0
        ),
        StatusCode::Ok
    );
    for kind in [
        TweenValueKind::Scalar as u8,
        TweenValueKind::Vector4 as u8,
        255,
    ] {
        assert_eq!(
            acacia_tween_set_from_typed(id.index, id.generation, kind, 9.0, 9.0, 9.0, 9.0),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_tween_set_from(id.index, id.generation, f32::NAN, 0.0, 0.0, 0.0),
        StatusCode::InvalidArgument
    );
    tween_system_tick(&mut world, 0.0);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::new(2.0, 3.0, 4.0)
    );
}

#[test]
fn quaternion_start_values_keep_w_and_normalize_without_overflow() {
    let mut world = make_world(4);
    let entity = spawn_with_transform(&mut world);
    let _guard = enter(&mut world);
    let (mut index, mut generation) = (0, 0);
    assert_eq!(
        acacia_tween_create_rotation(
            ffi_entity(entity),
            0.0,
            0.0,
            0.0,
            f32::MAX,
            1.0,
            &mut index,
            &mut generation
        ),
        StatusCode::Ok
    );
    for w in [2.0, f32::MAX, f32::MIN_POSITIVE] {
        assert_eq!(
            acacia_tween_set_from_typed(
                index,
                generation,
                TweenValueKind::Quaternion as u8,
                0.0,
                0.0,
                0.0,
                w
            ),
            StatusCode::Ok
        );
        tween_system_tick(&mut world, 0.0);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .rotation,
            glam::Quat::IDENTITY
        );
    }
    assert_eq!(
        acacia_tween_set_from_typed(
            index,
            generation,
            TweenValueKind::Quaternion as u8,
            0.0,
            0.0,
            0.0,
            0.0
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        world
            .resource::<TweenPool>()
            .get(acacia_tween::TweenId { index, generation })
            .unwrap()
            .value_from,
        TweenValue::Quat(glam::Quat::IDENTITY)
    );
}

#[test]
fn scalar_and_color_starts_round_trip_all_components() {
    use super::create::{bytes_of, floats, register_bytes};
    use acacia_tween::ffi::{acacia_tween_create_color, acacia_tween_create_float};
    let mut world = make_world(4);
    let entity = world.spawn();
    let (component, raw_component) = register_bytes(&mut world, 20);
    world
        .add_component_by_id(entity, component, &bytes_of(&[0.0; 5]))
        .unwrap();
    let _guard = enter(&mut world);
    let (mut index, mut generation) = (0, 0);
    assert_eq!(
        acacia_tween_create_float(
            ffi_entity(entity),
            raw_component,
            0,
            10.0,
            1.0,
            &mut index,
            &mut generation
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tween_set_from_typed(
            index,
            generation,
            TweenValueKind::Scalar as u8,
            2.0,
            0.0,
            0.0,
            0.0
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tween_create_color(
            ffi_entity(entity),
            raw_component,
            4,
            1.0,
            1.0,
            1.0,
            1.0,
            1.0,
            &mut index,
            &mut generation
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tween_set_from_typed(
            index,
            generation,
            TweenValueKind::Vector4 as u8,
            0.1,
            0.2,
            0.3,
            0.8
        ),
        StatusCode::Ok
    );
    tween_system_tick(&mut world, 0.0);
    assert_eq!(floats(&world, entity, component), [2.0, 0.1, 0.2, 0.3, 0.8]);
}

#[test]
fn zero_duration_infinite_repetition_is_rejected_at_the_boundary() {
    use acacia_tween::ffi::acacia_tween_set_loops;
    let mut world = make_world(1);
    let entity = spawn_with_transform(&mut world);
    let _guard = enter(&mut world);
    let (mut index, mut generation) = (0, 0);
    assert_eq!(
        acacia_tween_create_position(
            ffi_entity(entity),
            1.0,
            0.0,
            0.0,
            0.0,
            &mut index,
            &mut generation
        ),
        StatusCode::Ok
    );
    for mode in [1, 2] {
        assert_eq!(
            acacia_tween_set_loops(index, generation, 0, mode),
            StatusCode::InvalidArgument
        );
    }
    assert_eq!(
        acacia_tween_set_loops(index, generation, 100, 1),
        StatusCode::Ok
    );
    tween_system_tick(&mut world, 0.0);
    assert_eq!(world.resource::<TweenPool>().live_count(), 0);
}

#[test]
fn forced_ping_pong_completion_matches_the_natural_terminal_value() {
    use acacia_tween::ffi::acacia_tween_set_loops;
    let mut world = make_world(1);
    let _guard = enter(&mut world);
    let (entity, id) = super::lifecycle::create(&mut world, 0);
    assert_eq!(
        acacia_tween_set_loops(id.index, id.generation, 2, 2),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tween_complete(id.index, id.generation),
        StatusCode::Ok
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::ZERO
    );
}
