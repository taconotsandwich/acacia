use super::outcomes::reported_outcome;

use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn sole_root_staging_matches_general_ordering_for_capture_repetition_and_markers() {
    fn fixture(general: bool, mode: TweenCycleMode) -> (World, acacia_core::Entity, TweenHandle, Arc<AtomicUsize>) {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let mut clip = TweenClip::sequence();
        for i in 0..8 {
            let to = Vector3::new(i as f32, (i * i) as f32, 0.);
            let target = TweenTarget::local_position_3d(entity).unwrap();
            let duration = if i % 3 == 0 { 0. } else { 0.017 };
            let leaf = if i % 2 == 0 {
                TweenClip::from_to(target, Vector3::splat(-1.), to, duration, Default::default())
            } else {
                TweenClip::to(target, to, duration, Default::default())
            }
            .unwrap();
            let counter = calls.clone();
            clip = clip
                .append(leaf)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(move |_| {
                    counter.fetch_add(1, Ordering::Relaxed);
                }))
                .unwrap();
        }
        let handle = acacia_tween::engine::clip_play(
            &clip
                .with(
                    TweenSettings::default().with_repeat(
                        match mode {
                            TweenCycleMode::Restart => TweenRepeat::restart(4),
                            TweenCycleMode::Yoyo => TweenRepeat::yoyo(2),
                            TweenCycleMode::Rewind => TweenRepeat::rewind(2),
                            TweenCycleMode::Incremental => TweenRepeat::incremental(4),
                            _ => unreachable!("the loop names every mode"),
                        }
                        .unwrap(),
                    ),
                )
                .unwrap(),
            &mut world,
        )
        .unwrap();
        if general {
            acacia_tween::engine::clip_play(&TweenClip::delay(1000.).unwrap(), &mut world).unwrap();
        }
        (world, entity, handle, calls)
    }
    for mode in [
        TweenCycleMode::Restart,
        TweenCycleMode::Yoyo,
        TweenCycleMode::Rewind,
        TweenCycleMode::Incremental,
    ] {
        for deltas in [&[0., 0.031, 0.017, 0.084, 1.3][..], &[2.][..]] {
            let (mut fast, a, left, a_calls) = fixture(false, mode);
            let (mut general, b, right, b_calls) = fixture(true, mode);
            for &delta in deltas {
                for world in [&mut fast, &mut general] {
                    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
                    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
                }
                assert_eq!(
                    fast.get_component::<Transform3D>(a).unwrap().local_position(),
                    general.get_component::<Transform3D>(b).unwrap().local_position(),
                    "{mode:?}, delta={delta}"
                );
                let a = acacia_tween::engine::handle_get_snapshot(&left, &fast);
                let b = acacia_tween::engine::handle_get_snapshot(&right, &general);
                assert_eq!(
                    a.map(|s| (s.elapsed, s.completed_cycles)),
                    b.map(|s| (s.elapsed, s.completed_cycles))
                );
                if a.is_none() {
                    assert_eq!(
                        reported_outcome(&mut fast, &left),
                        reported_outcome(&mut general, &right)
                    );
                }
                assert_eq!(a_calls.load(Ordering::Relaxed), b_calls.load(Ordering::Relaxed));
            }
        }
    }
}
