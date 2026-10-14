use super::*;

fn run(mode: LoopMode, duration: f32, steps: &[f32]) -> (Vec3, Option<u64>, usize) {
    let mut world = make_world(4, 1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let id = pool_mut(&mut world).alloc(make_position_tween(
        entity,
        Vec3::ZERO,
        Vec3::X,
        duration,
        EaseKind::InQuad,
        mode,
        0.0,
        u32::MAX,
    ));
    for &delta in steps {
        tween_system_tick(&mut world, delta);
    }
    let value = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    let cycles = pool(&world).get(id).map(|tween| tween.loop_count);
    (value, cycles, completed_count(&mut world))
}

#[test]
fn large_delta_completes_every_crossed_finite_cycle_once() {
    for mode in [LoopMode::Loop(3), LoopMode::PingPong(2)] {
        let large = run(mode, 0.25, &[1.125]);
        let small = run(mode, 0.25, &[0.125; 9]);
        assert_eq!(large, small, "{mode:?}");
        assert_eq!(large.1, None);
        assert_eq!(large.2, 1);
    }
}

#[test]
fn infinite_loops_sample_the_residual_cycle_in_the_correct_direction() {
    for mode in [LoopMode::Loop(0), LoopMode::PingPong(0)] {
        let large = run(mode, 0.25, &[0.875]);
        let small = run(mode, 0.25, &[0.125; 7]);
        assert_eq!(large, small, "{mode:?}");
        assert_eq!(large.1, Some(3));
        assert_eq!(large.2, 0);
        let expected = if matches!(mode, LoopMode::PingPong(_)) {
            0.75
        } else {
            0.25
        };
        assert_eq!(large.0, Vec3::X * expected);
    }
}

#[test]
fn zero_duration_finite_repetition_resolves_without_an_extra_frame_per_cycle() {
    assert_eq!(run(LoopMode::Loop(100), 0.0, &[0.0]), (Vec3::X, None, 1));
    assert_eq!(
        run(LoopMode::PingPong(100), 0.0, &[0.0]),
        (Vec3::ZERO, None, 1)
    );
}

#[test]
fn invalid_delta_leaves_playback_unchanged() {
    assert_eq!(
        run(LoopMode::Once, 1.0, &[f32::NAN, -1.0, f32::INFINITY]),
        (Vec3::ZERO, Some(0), 0)
    );
}
