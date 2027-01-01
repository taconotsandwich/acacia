use acacia_core::{Entity, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    Curve, CurveInterpolation, CurveKey, Ease, TweenClip, TweenClock, TweenRepeat, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use std::sync::{Arc, Mutex};

fn setup() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    (world, entity)
}
fn move_to(entity: Entity, to: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X * to,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn tick(world: &mut World, dt: f64) {
    runtime::advance(world, dt, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(world).is_empty());
}
fn x(world: &World, entity: Entity) -> f32 {
    world.get_component::<Transform3D>(entity).unwrap().local_position().x
}
fn marker(events: &Arc<Mutex<Vec<u8>>>, value: u8) -> TweenClip {
    let events = events.clone();
    acacia_tween::engine::clip_callback(move |_| events.lock().unwrap().push(value))
}

#[test]
fn sequence_easing_moves_activation_and_preserves_captured_start_values() {
    let (mut world, entity) = setup();
    let events = Arc::new(Mutex::new(Vec::new()));
    let clip = move_to(entity, 10.)
        .append(marker(&events, 1))
        .unwrap()
        .append(move_to(entity, 20.))
        .unwrap()
        .with(TweenSettings {
            ease: Ease::InQuad,
            ..Default::default()
        })
        .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    for (time, expected, count) in [(0.5, 1.25, 0), (0.5, 5., 0), (0.5, 11.25, 1), (0.5, 20., 1)] {
        tick(&mut world, time);
        assert!((x(&world, entity) - expected).abs() < 1e-4);
        assert_eq!(events.lock().unwrap().len(), count);
    }
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
}

#[test]
fn nonlinear_marker_order_matches_large_and_small_updates_across_roots() {
    let run = |deltas: &[f64]| {
        let (mut world, entity) = setup();
        let events = Arc::new(Mutex::new(Vec::new()));
        acacia_tween::engine::clip_play(
            &move_to(entity, 10.)
                .append(marker(&events, 1))
                .unwrap()
                .append(TweenClip::delay(1.).unwrap())
                .unwrap()
                .with(TweenSettings {
                    ease: Ease::InQuad,
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        acacia_tween::engine::clip_play(
            &TweenClip::delay(1.25).unwrap().append(marker(&events, 2)).unwrap(),
            &mut world,
        )
        .unwrap();
        for &dt in deltas {
            tick(&mut world, dt);
        }

        events.lock().unwrap().clone()
    };
    assert_eq!(run(&[2.]), vec![2, 1]);
    assert_eq!(run(&[0.125; 16]), vec![2, 1]);
}

#[test]
fn oscillating_curves_restore_future_children_and_deliver_each_crossing_once() {
    let curve = Curve::try_normalized(
        &[(0., 0.), (0.25, 1.), (0.5, 0.), (1., 1.)].map(|(time, value)| CurveKey::new(time, value)),
        CurveInterpolation::Linear,
    )
    .unwrap();
    for partition in [false, true] {
        let (mut world, first) = setup();
        let second = world.spawn();
        world.add_component(second, Transform3D::default());
        let events = Arc::new(Mutex::new(Vec::new()));
        let clip = move_to(first, 10.)
            .append(move_to(second, 20.))
            .unwrap()
            .insert(1., marker(&events, 1))
            .unwrap()
            .with(TweenSettings {
                curve: Some(curve.clone()),
                ..Default::default()
            })
            .unwrap();
        let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        if partition {
            for _ in 0..16 {
                tick(&mut world, 0.125);
            }
        } else {
            tick(&mut world, 2.);
        }
        assert_eq!(*events.lock().unwrap(), vec![1, 1, 1]);
        assert_eq!((x(&world, first), x(&world, second)), (10., 20.));
        assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    }
    let (mut world, first) = setup();
    let second = world.spawn();
    world.add_component(second, Transform3D::default());
    acacia_tween::engine::clip_play(
        &move_to(first, 10.)
            .append(move_to(second, 20.))
            .unwrap()
            .with(TweenSettings {
                curve: Some(curve),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(x(&world, second), 20.);
    tick(&mut world, 0.5);
    assert_eq!((x(&world, first), x(&world, second)), (0., 0.));
}

#[test]
fn sequence_yoyo_and_rewind_reverse_easing_differently() {
    for (repeat, expected) in [
        (TweenRepeat::yoyo(1).unwrap(), 9.375),
        (TweenRepeat::rewind(1).unwrap(), 5.625),
    ] {
        let (mut world, entity) = setup();
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::sequence()
                .append(move_to(entity, 10.))
                .unwrap()
                .with(TweenSettings {
                    ease: Ease::InQuad,
                    repeat,
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        tick(&mut world, 1.25);
        assert_eq!(x(&world, entity), expected);
        acacia_tween::engine::handle_seek(&handle, &mut world, 0.25).unwrap();
        assert_eq!(x(&world, entity), 0.625);
    }
}

#[test]
fn nested_easing_and_incremental_groups_share_inverse_capture_times() {
    let (mut world, entity) = setup();
    let inner = TweenClip::sequence()
        .append(move_to(entity, 10.))
        .unwrap()
        .with(TweenSettings {
            ease: Ease::InQuad,
            repeat: TweenRepeat::incremental(2).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .append(inner)
            .unwrap()
            .with(TweenSettings {
                ease: Ease::InQuad,
                repeat: TweenRepeat::incremental(2).unwrap(),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 3.);
    assert!((x(&world, entity) - 22.5).abs() < 1e-4);
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert!((x(&world, entity) - 40.).abs() < 1e-4);
}

#[test]
fn all_easing_families_preserve_crossing_order_across_tick_partitions() {
    let mut settings_list: Vec<TweenSettings> = Ease::BUILT_IN_ALL
        .into_iter()
        .map(|ease| TweenSettings {
            ease,
            repeat: TweenRepeat::yoyo(2).unwrap(),
            ..Default::default()
        })
        .collect();
    for ease in [
        Ease::in_back(4.).unwrap(),
        Ease::out_back(4.).unwrap(),
        Ease::in_out_back(4.).unwrap(),
        Ease::in_elastic(2., 0.1).unwrap(),
        Ease::out_elastic(2., 0.1).unwrap(),
        Ease::in_out_elastic(2., 0.1).unwrap(),
        Ease::CSS_EASE,
        Ease::Steps {
            count: 4,
            position: acacia_tween::StepPosition::JumpEnd,
        },
    ] {
        settings_list.push(TweenSettings {
            ease,
            repeat: TweenRepeat::yoyo(2).unwrap(),
            ..Default::default()
        });
    }
    for curve in [
        Curve::try_normalized(
            &[
                CurveKey::hermite(0., 0., 0., 12.),
                CurveKey::hermite(0.5, 0.5, -12., 12.),
                CurveKey::hermite(1., 1., -12., 0.),
            ],
            CurveInterpolation::CubicHermite,
        )
        .unwrap(),
        Curve::try_normalized(
            &[CurveKey::new(0., 0.4), CurveKey::new(1., 0.6)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    ] {
        settings_list.push(TweenSettings {
            curve: Some(curve),
            repeat: TweenRepeat::yoyo(2).unwrap(),
            ..Default::default()
        });
    }
    for settings in settings_list {
        let run = |partition| {
            let mut world = World::new();
            let events = Arc::new(Mutex::new(Vec::new()));
            let mut clip = TweenClip::sequence().append(TweenClip::delay(1.).unwrap()).unwrap();
            for (i, time) in [0., 0.25, 0.5, 0.75, 1.].into_iter().enumerate() {
                clip = clip.insert(time, marker(&events, i as u8)).unwrap();
            }
            acacia_tween::engine::clip_play(&clip.with(settings.clone()).unwrap(), &mut world).unwrap();
            if partition {
                for _ in 0..64 {
                    tick(&mut world, 0.0625);
                }
            } else {
                tick(&mut world, 4.);
            }

            events.lock().unwrap().clone()
        };
        assert_eq!(run(false), run(true), "{settings:?}");
    }
}
