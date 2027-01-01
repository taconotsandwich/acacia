#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::World;
use acacia_tween::*;
use outcomes::reported_outcome;
use std::sync::{Arc, Mutex};
#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn advance(world: &mut World, seconds: f64) {
    runtime::advance(world, seconds, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}
fn scalar(initial: f32) -> (TweenTarget<f32>, Arc<Mutex<Vec<f32>>>) {
    let values = Arc::new(Mutex::new(Vec::with_capacity(256)));
    let capture = values.clone();
    (
        acacia_tween::engine::target_output(initial, move |_, value| capture.lock().unwrap().push(value)).unwrap(),
        values,
    )
}
#[test]
fn outputs_are_inert_and_sequences_capture_native_values_before_delivery() {
    let mut world = World::new();
    let (target, values) = scalar(0.);
    let clip = TweenClip::to(target.clone(), 10., 1., Default::default())
        .unwrap()
        .append(TweenClip::delay(0.5).unwrap())
        .unwrap()
        .append(TweenClip::to(target, 20., 1., Default::default()).unwrap())
        .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    assert!(values.lock().unwrap().is_empty());
    advance(&mut world, 2.);
    assert!(values.lock().unwrap().is_empty());
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(report.invoked, 1);
    assert_eq!(*values.lock().unwrap(), [15.]);
    acacia_tween::engine::handle_on_complete(&handle, &mut world, {
        let values = values.clone();
        move |_| assert_eq!(*values.lock().unwrap(), [15., 20.])
    })
    .unwrap();
    advance(&mut world, 0.5);
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
    acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    advance(&mut world, 0.5);
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(values.lock().unwrap().last(), Some(&15.));
}
#[test]
fn coalesced_outputs_follow_last_write_order_and_isolate_panics() {
    let mut world = World::new();
    let (a, values) = scalar(0.);
    let b = acacia_tween::engine::target_output(0., |_, _| panic!("setter failed")).unwrap();
    let bad =
        acacia_tween::engine::clip_play(&TweenClip::to(b, 1., 1., Default::default()).unwrap(), &mut world).unwrap();
    let good = acacia_tween::engine::clip_play(
        &TweenClip::to(a.clone(), 10., 1., Default::default()).unwrap(),
        &mut world,
    )
    .unwrap();
    advance(&mut world, 0.5);
    let replacement =
        acacia_tween::engine::clip_play(&TweenClip::to(a, 20., 1., Default::default()).unwrap(), &mut world).unwrap();
    advance(&mut world, 0.5);
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(report.invoked, 2);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].playback, bad.id());
    assert_eq!(*values.lock().unwrap(), [12.5]);
    assert_eq!(reported_outcome(&mut world, &good), TweenOutcome::Replaced);
    acacia_tween::engine::handle_kill(&replacement, &mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}
#[test]
fn output_axes_share_native_values_and_preview_restores() {
    let mut world = World::new();
    let values = Arc::new(Mutex::new(Vec::new()));
    let capture = values.clone();
    let target = acacia_tween::engine::target_output(acacia_core::Vector2::new(2., 4.), move |_, v| {
        capture.lock().unwrap().push(v)
    })
    .unwrap();
    let x = TweenClip::to(
        TweenTarget::axis(target.clone(), TweenAxis::X).unwrap(),
        10.,
        1.,
        Default::default(),
    )
    .unwrap();
    let y = TweenClip::to(
        TweenTarget::axis(target, TweenAxis::Y).unwrap(),
        20.,
        1.,
        Default::default(),
    )
    .unwrap();
    let clip = x.join(y).unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
        TweenPlugin::drain_callbacks(preview.world_mut());
        assert_eq!(values.lock().unwrap().last(), Some(&acacia_core::Vector2::new(6., 12.)));
    }
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(values.lock().unwrap().last(), Some(&acacia_core::Vector2::new(2., 4.)));
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}
#[test]
fn output_capacity_recycles_after_kill_reset_and_preview() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            tweens: 1,
            sequences: 1,
            timeline_nodes: 4,
            callbacks: 1,
            pending_notifications: 8,
        },
    )
    .unwrap();
    let (target, _) = scalar(0.);
    let clip = TweenClip::to(target, 10., 1., Default::default()).unwrap();
    for _ in 0..128 {
        let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        advance(&mut world, 0.25);
        assert_eq!(
            acacia_tween::engine::clip_play(&clip, &mut world).unwrap_err(),
            TweenError::CapacityExceeded
        );
        acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
    }
    acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    advance(&mut world, 0.25);
    let report = TweenPlugin::reset(&mut world);
    assert!(report.failures.is_empty());
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
    {
        let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
        preview.seek(0.5).unwrap();
    }
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}
#[test]
fn output_callbacks_are_released_once_their_writers_end() {
    let mut world = World::new();
    let held = Arc::new(());
    let capture = held.clone();
    let target = acacia_tween::engine::target_output(0f32, move |_, _| {
        let _ = &capture;
    })
    .unwrap();
    let handle =
        acacia_tween::engine::clip_play(&TweenClip::to(target, 1., 1., Default::default()).unwrap(), &mut world)
            .unwrap();
    advance(&mut world, 0.25);
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    advance(&mut world, 0.25);
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(Arc::strong_count(&held), 1);
}
#[test]
fn a_callback_can_kill_its_own_tween_while_it_runs() {
    let mut world = World::new();
    let own = Arc::new(Mutex::new(None::<TweenHandle>));
    let (cell, calls) = (own.clone(), Arc::new(Mutex::new(0)));
    let count = calls.clone();
    let target = acacia_tween::engine::target_output(0f32, move |world, _| {
        *count.lock().unwrap() += 1;
        acacia_tween::engine::handle_kill(&cell.lock().unwrap().unwrap(), world).unwrap();
    })
    .unwrap();
    let handle =
        acacia_tween::engine::clip_play(&TweenClip::to(target, 1., 1., Default::default()).unwrap(), &mut world)
            .unwrap();
    *own.lock().unwrap() = Some(handle);
    advance(&mut world, 0.25);
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(*calls.lock().unwrap(), 1);
    assert_eq!(Arc::strong_count(&calls), 1);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}
#[test]
fn a_callback_can_rewrite_its_own_output_while_it_runs() {
    let mut world = World::new();
    let own = Arc::new(Mutex::new(None::<TweenHandle>));
    let (cell, values) = (own.clone(), Arc::new(Mutex::new(Vec::new())));
    let capture = values.clone();
    let target = acacia_tween::engine::target_output(0f32, move |world, value| {
        let mut values = capture.lock().unwrap();
        values.push(value);
        if values.len() == 1 {
            acacia_tween::engine::handle_seek(&cell.lock().unwrap().unwrap(), world, 0.75).unwrap();
        }
    })
    .unwrap();
    let handle =
        acacia_tween::engine::clip_play(&TweenClip::to(target, 8., 1., Default::default()).unwrap(), &mut world)
            .unwrap();
    *own.lock().unwrap() = Some(handle);
    advance(&mut world, 0.25);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*values.lock().unwrap(), [2.]);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*values.lock().unwrap(), [2., 6.]);
    advance(&mut world, 0.125);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*values.lock().unwrap(), [2., 6., 7.]);
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(Arc::strong_count(&values), 1);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}
#[test]
fn an_output_shared_between_worlds_delivers_to_each_world_once() {
    let mut worlds = [World::new(), World::new()];
    let (target, values) = scalar(0.);
    for world in &mut worlds {
        acacia_tween::engine::clip_play(
            &TweenClip::to(target.clone(), 8., 1., Default::default()).unwrap(),
            world,
        )
        .unwrap();
    }
    // The second world activates after the first sampled, so it starts from 1.
    for expected in [[2., 2.75], [4., 4.5]] {
        for _ in 0..2 {
            for world in &mut worlds {
                advance(world, 0.125);
            }
        }
        for world in &mut worlds {
            assert_eq!(TweenPlugin::drain_callbacks(world).invoked, 1);
        }
        assert_eq!(*values.lock().unwrap(), expected);
        values.lock().unwrap().clear();
    }
}
#[test]
fn output_sampling_dispatch_and_completion_do_not_allocate() {
    let mut world = World::new();
    let target = acacia_tween::engine::target_output(0f32, |_, _| {}).unwrap();
    let handle =
        acacia_tween::engine::clip_play(&TweenClip::to(target, 1., 1., Default::default()).unwrap(), &mut world)
            .unwrap();
    let (_, count) = allocations_during(|| {
        for _ in 0..128 {
            advance(&mut world, 1. / 128.);
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        }
    });
    assert_eq!(count, 0);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
}

#[test]
fn reentrant_reset_cancels_later_runtime_outputs_but_restores_preview() {
    let mut world = World::new();
    let reset = acacia_tween::engine::target_output(0f32, |world, _| {
        TweenPlugin::reset(world);
    })
    .unwrap();
    let (later, values) = scalar(0.);
    acacia_tween::engine::clip_play(&TweenClip::to(reset, 1., 1., Default::default()).unwrap(), &mut world).unwrap();
    acacia_tween::engine::clip_play(&TweenClip::to(later, 1., 1., Default::default()).unwrap(), &mut world).unwrap();
    advance(&mut world, 1.);
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert!(values.lock().unwrap().is_empty());
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
    let (target, values) = scalar(2.);
    let clip = TweenClip::to(target, 10., 1., Default::default()).unwrap();
    let mut preview = TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
    preview.seek(0.5).unwrap();
    TweenPlugin::drain_callbacks(preview.world_mut());
    assert_eq!(*values.lock().unwrap(), [6.]);
    assert!(TweenPlugin::reset(preview.world_mut()).failures.is_empty());
    assert_eq!(*values.lock().unwrap(), [6., 2.]);
}

#[test]
fn output_callbacks_can_enqueue_new_work_without_delivering_it_in_this_epoch() {
    let mut world = World::new();
    let (next, values) = scalar(0.);
    let target = acacia_tween::engine::target_output(0f32, move |world, _| {
        acacia_tween::engine::clip_play(&TweenClip::to(next.clone(), 4., 0., Default::default()).unwrap(), world)
            .unwrap();
        advance(world, 0.);
        assert_eq!(TweenPlugin::drain_callbacks(world).invoked, 0);
    })
    .unwrap();
    acacia_tween::engine::clip_play(&TweenClip::to(target, 1., 0., Default::default()).unwrap(), &mut world).unwrap();
    advance(&mut world, 0.);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert!(values.lock().unwrap().is_empty());
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*values.lock().unwrap(), [4.]);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}

#[test]
fn punch_damping_decays_output_amplitude_over_time() {
    let mut world = World::new();
    let (target, values) = scalar(0.);
    acacia_tween::engine::clip_play(
        &TweenEffects::punch(
            target,
            2.,
            1.,
            TweenPunchSettings {
                frequency: 1.,
                damping: 2.,
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    advance(&mut world, 0.25);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    let sampled = *values.lock().unwrap().last().unwrap();
    let expected = (1.5 * (-0.5_f64).exp()) as f32;
    assert!(
        (sampled - expected).abs() < 1e-5,
        "sampled={sampled}, expected={expected}"
    );
}

#[test]
fn require_output_space_reserves_active_count_plus_preview_writers() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            tweens: 2,
            sequences: 5,
            timeline_nodes: 16,
            callbacks: 8,
            pending_notifications: 14,
        },
    )
    .unwrap();
    let (active_target, _) = scalar(0.);
    acacia_tween::engine::clip_play(
        &TweenClip::to(active_target, 10., 1., Default::default()).unwrap(),
        &mut world,
    )
    .unwrap();
    for _ in 0..4 {
        acacia_tween::engine::clip_play(
            &TweenClip::delay(1.)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(|_| {}))
                .unwrap(),
            &mut world,
        )
        .unwrap();
    }
    let (preview_target, _) = scalar(0.);
    let preview_clip = TweenClip::to(preview_target, 5., 1., Default::default()).unwrap();
    let mut preview = TweenPreview::begin(&mut world, &preview_clip, &TweenBindings::new()).unwrap();
    assert_eq!(
        runtime::advance(preview.world_mut(), 0.25, TweenClock::GAME, TweenUpdatePhase::Update),
        Ok(())
    );
    preview.restore().unwrap();
}

#[test]
fn shake_returns_exact_baseline_when_curve_hits_unit_progress_mid_clip() {
    let mut world = World::new();
    let (target, values) = scalar(0.);
    let curve = Curve::try_normalized(
        &[CurveKey::new(0., 0.), CurveKey::new(0.5, 1.), CurveKey::new(1., 0.25)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    acacia_tween::engine::clip_play(
        &TweenEffects::shake(
            target,
            100.,
            1.,
            TweenShakeSettings {
                frequency: 3.,
                damping: 0.,
                seed: 7,
            },
        )
        .unwrap()
        .with(TweenSettings {
            curve: Some(curve),
            ..Default::default()
        })
        .unwrap(),
        &mut world,
    )
    .unwrap();
    advance(&mut world, 0.5);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(values.lock().unwrap().as_slice(), &[0.]);
}
