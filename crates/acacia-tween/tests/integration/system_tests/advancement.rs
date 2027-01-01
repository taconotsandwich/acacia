use super::*;

fn run(mode: TweenCycleMode, cycles: u64, duration: f64, steps: &[f64]) -> (Vector3, Option<u64>, usize) {
    let mut world = make_world(4);
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::UNIT_X,
            duration,
            TweenSettings {
                ease: acacia_tween::Ease::InQuad,
                repeat: if cycles == 0 {
                    acacia_tween::TweenRepeat::forever(mode)
                } else if mode == TweenCycleMode::Yoyo {
                    acacia_tween::TweenRepeat::yoyo((cycles / 2) as u32).unwrap()
                } else {
                    acacia_tween::TweenRepeat::restart(cycles as u32).unwrap()
                },
                ..Default::default()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    for &delta in steps {
        let _ = runtime::advance(&mut world, delta, TweenClock::GAME, TweenUpdatePhase::Update);
    }
    let value = world.get_component::<Transform3D>(entity).unwrap().local_position();
    let cycles = acacia_tween::engine::handle_is_active(&handle, &world).then(|| {
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .completed_cycles
    });
    (value, cycles, completed_count(&mut world))
}

#[test]
fn large_delta_completes_every_crossed_finite_cycle_once() {
    for (mode, cycles) in [(TweenCycleMode::Restart, 3), (TweenCycleMode::Yoyo, 4)] {
        let large = run(mode, cycles, 0.25, &[1.125]);
        let small = run(mode, cycles, 0.25, &[0.125; 9]);
        assert_eq!(large, small, "{mode:?}");
        assert_eq!(large.1, None);
        assert_eq!(large.2, 1);
    }
}

#[test]
fn infinite_loops_sample_the_residual_cycle_in_the_correct_direction() {
    for mode in [TweenCycleMode::Restart, TweenCycleMode::Yoyo] {
        let cycles = 0;
        let large = run(mode, cycles, 0.25, &[0.875]);
        let small = run(mode, cycles, 0.25, &[0.125; 7]);
        assert_eq!(large, small, "{mode:?}");
        assert_eq!(large.1, Some(3));
        assert_eq!(large.2, 0);
        let expected = if mode == TweenCycleMode::Yoyo { 0.75 } else { 0.25 };
        assert_eq!(large.0, Vector3::UNIT_X * expected);
    }
}

#[test]
fn zero_duration_finite_repetition_resolves_without_an_extra_frame_per_cycle() {
    assert_eq!(
        run(TweenCycleMode::Restart, 100, 0.0, &[0.0]),
        (Vector3::UNIT_X, None, 1)
    );
    assert_eq!(run(TweenCycleMode::Yoyo, 200, 0.0, &[0.0]), (Vector3::ZERO, None, 1));
}

#[test]
fn invalid_delta_leaves_playback_unchanged() {
    assert_eq!(
        run(TweenCycleMode::Restart, 1, 1.0, &[f64::NAN, -1.0, f64::INFINITY]),
        (Vector3::ZERO, Some(0), 0)
    );
}

#[test]
fn separate_world_and_parent_roots_keep_hierarchy_write_order_across_intermediate_frames() {
    use acacia_ecs::hierarchy::Parent;
    let mut world = make_world(4);
    world.register_component::<Parent>("Parent");
    let parent = world.spawn();
    world.add_component(parent, Transform3D::identity());
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, Transform3D::identity());
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vector3::UNIT_X * 10.,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(parent).unwrap(),
            Vector3::UNIT_X * 4.,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 0.25, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(parent).unwrap().local_position().x,
        1.0
    );
    assert_eq!(
        world.get_component::<Transform3D>(child).unwrap().local_position().x,
        1.5
    );
    runtime::advance(&mut world, 0.25, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(parent).unwrap().local_position().x,
        2.0
    );
    assert_eq!(
        world.get_component::<Transform3D>(child).unwrap().local_position().x,
        3.0
    );
}
