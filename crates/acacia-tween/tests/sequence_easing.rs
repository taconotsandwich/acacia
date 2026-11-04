#![cfg(feature = "dimension-3d")]

use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenCurve, TweenCurveInterpolation, TweenCurveKey, TweenEase,
    TweenRepeat, TweenSettings, TweenTarget, TweenUpdatePhase, ease::EaseKind, runtime,
};
use glam::Vec3;
use std::sync::{Arc, Mutex};

fn setup() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    (world, entity)
}
fn move_to(entity: Entity, to: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::X * to,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn tick(world: &mut World, dt: f64) {
    runtime::advance(world, dt, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(world).is_empty());
}
fn x(world: &World, entity: Entity) -> f32 {
    world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x
}
fn marker(events: &Arc<Mutex<Vec<u8>>>, value: u8) -> TweenClip {
    let events = events.clone();
    TweenClip::callback(move |_| events.lock().unwrap().push(value))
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
            ease: EaseKind::InQuad.into(),
            ..Default::default()
        })
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    for (time, expected, count) in [(0.5, 1.25, 0), (0.5, 5., 0), (0.5, 11.25, 1), (0.5, 20., 1)] {
        tick(&mut world, time);
        assert!((x(&world, entity) - expected).abs() < 1e-4);
        assert_eq!(events.lock().unwrap().len(), count);
    }
    assert!(!handle.is_active(&world));
}

#[test]
fn nonlinear_marker_order_matches_large_and_small_updates_across_roots() {
    let run = |deltas: &[f64]| {
        let (mut world, entity) = setup();
        let events = Arc::new(Mutex::new(Vec::new()));
        move_to(entity, 10.)
            .append(marker(&events, 1))
            .unwrap()
            .append(TweenClip::delay(1.).unwrap())
            .unwrap()
            .with(TweenSettings {
                ease: EaseKind::InQuad.into(),
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        TweenClip::delay(1.25)
            .unwrap()
            .append(marker(&events, 2))
            .unwrap()
            .play(&mut world)
            .unwrap();
        for &dt in deltas {
            tick(&mut world, dt);
        }
        let result = events.lock().unwrap().clone();
        result
    };
    assert_eq!(run(&[2.]), vec![2, 1]);
    assert_eq!(run(&[0.125; 16]), vec![2, 1]);
}

#[test]
fn oscillating_curves_restore_future_children_and_deliver_each_crossing_once() {
    let curve = TweenCurve::create(
        &[(0., 0.), (0.25, 1.), (0.5, 0.), (1., 1.)].map(|(time, value)| TweenCurveKey {
            time,
            value,
            in_tangent: 0.,
            out_tangent: 0.,
        }),
        TweenCurveInterpolation::Linear,
    )
    .unwrap();
    for partition in [false, true] {
        let (mut world, first) = setup();
        let second = world.spawn();
        world.add_component(second, LocalTransform3D::default());
        let events = Arc::new(Mutex::new(Vec::new()));
        let clip = move_to(first, 10.)
            .append(move_to(second, 20.))
            .unwrap()
            .insert(1., marker(&events, 1))
            .unwrap()
            .with(TweenSettings {
                ease: TweenEase::curve(curve.clone()),
                ..Default::default()
            })
            .unwrap();
        let handle = clip.play(&mut world).unwrap();
        if partition {
            for _ in 0..16 {
                tick(&mut world, 0.125);
            }
        } else {
            tick(&mut world, 2.);
        }
        assert_eq!(*events.lock().unwrap(), vec![1, 1, 1]);
        assert_eq!((x(&world, first), x(&world, second)), (10., 20.));
        assert!(!handle.is_active(&world));
    }
    let (mut world, first) = setup();
    let second = world.spawn();
    world.add_component(second, LocalTransform3D::default());
    move_to(first, 10.)
        .append(move_to(second, 20.))
        .unwrap()
        .with(TweenSettings {
            ease: TweenEase::curve(curve),
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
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
        let handle = TweenClip::sequence()
            .append(move_to(entity, 10.))
            .unwrap()
            .with(TweenSettings {
                ease: EaseKind::InQuad.into(),
                repeat,
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        tick(&mut world, 1.25);
        assert_eq!(x(&world, entity), expected);
        handle.seek(&mut world, 0.25).unwrap();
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
            ease: EaseKind::InQuad.into(),
            repeat: TweenRepeat::incremental(2).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = TweenClip::sequence()
        .append(inner)
        .unwrap()
        .with(TweenSettings {
            ease: EaseKind::InQuad.into(),
            repeat: TweenRepeat::incremental(2).unwrap(),
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 3.);
    assert!((x(&world, entity) - 22.5).abs() < 1e-4);
    handle.complete(&mut world).unwrap();
    assert!((x(&world, entity) - 40.).abs() < 1e-4);
}

#[test]
fn all_easing_families_preserve_crossing_order_across_tick_partitions() {
    let mut eases: Vec<_> = EaseKind::ALL.into_iter().map(TweenEase::built_in).collect();
    eases.extend([
        TweenEase::in_back(4.).unwrap(),
        TweenEase::out_back(4.).unwrap(),
        TweenEase::in_out_back(4.).unwrap(),
        TweenEase::in_elastic(2., 0.1).unwrap(),
        TweenEase::out_elastic(2., 0.1).unwrap(),
        TweenEase::in_out_elastic(2., 0.1).unwrap(),
        TweenEase::curve(
            TweenCurve::create(
                &[
                    TweenCurveKey {
                        time: 0.,
                        value: 0.,
                        in_tangent: 0.,
                        out_tangent: 12.,
                    },
                    TweenCurveKey {
                        time: 0.5,
                        value: 0.5,
                        in_tangent: -12.,
                        out_tangent: 12.,
                    },
                    TweenCurveKey {
                        time: 1.,
                        value: 1.,
                        in_tangent: -12.,
                        out_tangent: 0.,
                    },
                ],
                TweenCurveInterpolation::CubicHermite,
            )
            .unwrap(),
        ),
        TweenEase::curve(
            TweenCurve::create(
                &[
                    TweenCurveKey {
                        time: 0.,
                        value: 0.4,
                        in_tangent: 0.,
                        out_tangent: 0.,
                    },
                    TweenCurveKey {
                        time: 1.,
                        value: 0.6,
                        in_tangent: 0.,
                        out_tangent: 0.,
                    },
                ],
                TweenCurveInterpolation::Linear,
            )
            .unwrap(),
        ),
    ]);
    for ease in eases {
        let run = |partition| {
            let mut world = World::new();
            let events = Arc::new(Mutex::new(Vec::new()));
            let mut clip = TweenClip::sequence()
                .append(TweenClip::delay(1.).unwrap())
                .unwrap();
            for (i, time) in [0., 0.25, 0.5, 0.75, 1.].into_iter().enumerate() {
                clip = clip.insert(time, marker(&events, i as u8)).unwrap();
            }
            clip.with(TweenSettings {
                ease: ease.clone(),
                repeat: TweenRepeat::yoyo(2).unwrap(),
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
            if partition {
                for _ in 0..64 {
                    tick(&mut world, 0.0625);
                }
            } else {
                tick(&mut world, 4.);
            }
            let result = events.lock().unwrap().clone();
            result
        };
        assert_eq!(run(false), run(true), "{ease:?}");
    }
}
