use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenClock, TweenSettings, TweenUpdatePhase, runtime};
use std::sync::{Arc, Mutex};

fn play(steps: &[f64]) -> Vec<&'static str> {
    let mut world = World::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let marker = calls.clone();
    let ended = calls.clone();
    acacia_tween::engine::handle_on_complete(
        &acacia_tween::engine::clip_play(
            &TweenClip::delay(0.5)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(move |_| {
                    marker.lock().unwrap().push("marker")
                }))
                .unwrap()
                .append(TweenClip::delay(0.25).unwrap())
                .unwrap(),
            &mut world,
        )
        .unwrap(),
        &mut world,
        move |_| ended.lock().unwrap().push("long end"),
    )
    .unwrap();
    let ended = calls.clone();
    // A newer root finishes first, at frame time 0.125 with its own scale.
    let short_clip = TweenClip::delay(0.25)
        .unwrap()
        .with(TweenSettings {
            time_scale: 2.,
            ..Default::default()
        })
        .unwrap();
    let short_handle = acacia_tween::engine::clip_play(&short_clip, &mut world).unwrap();
    acacia_tween::engine::handle_on_complete(&short_handle, &mut world, move |_| {
        ended.lock().unwrap().push("short end")
    })
    .unwrap();
    for &delta in steps {
        runtime::advance(&mut world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        assert!(runtime::dispatch(&mut world).is_empty());
    }
    Arc::try_unwrap(calls).unwrap().into_inner().unwrap()
}

#[test]
fn markers_and_termination_share_chronological_order_across_tick_sizes() {
    let small = play(&[0.125; 8]);
    assert_eq!(small, ["short end", "marker", "long end"]);
    assert_eq!(play(&[1.]), small);
}

#[test]
fn equal_time_notifications_follow_root_creation_then_marker_before_termination() {
    for steps in [vec![1.], vec![0.25; 4]] {
        let mut world = World::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        for index in 0..2 {
            let marker = calls.clone();
            let end = calls.clone();
            acacia_tween::engine::handle_on_complete(
                &acacia_tween::engine::clip_play(
                    &TweenClip::delay(0.5)
                        .unwrap()
                        .append(acacia_tween::engine::clip_callback(move |_| {
                            marker.lock().unwrap().push((index, "marker"))
                        }))
                        .unwrap(),
                    &mut world,
                )
                .unwrap(),
                &mut world,
                move |_| end.lock().unwrap().push((index, "end")),
            )
            .unwrap();
        }
        for step in steps {
            runtime::advance(&mut world, step, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert!(runtime::dispatch(&mut world).is_empty());
        }
        assert_eq!(
            *calls.lock().unwrap(),
            [(0, "marker"), (0, "end"), (1, "marker"), (1, "end")]
        );
    }
}
