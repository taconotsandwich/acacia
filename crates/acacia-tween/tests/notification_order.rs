use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenClock, TweenSettings, TweenUpdatePhase, runtime};
use std::sync::{Arc, Mutex};

fn play(steps: &[f64]) -> Vec<&'static str> {
    let mut world = World::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let marker = calls.clone();
    let ended = calls.clone();
    TweenClip::delay(0.5)
        .unwrap()
        .append(TweenClip::callback(move |_| {
            marker.lock().unwrap().push("marker")
        }))
        .unwrap()
        .append(TweenClip::delay(0.25).unwrap())
        .unwrap()
        .play(&mut world)
        .unwrap()
        .on_complete(&mut world, move |_| ended.lock().unwrap().push("long end"))
        .unwrap();
    let ended = calls.clone();
    // A newer root finishes first, at frame time 0.125 with its own scale.
    TweenClip::delay(0.25)
        .unwrap()
        .with(TweenSettings {
            time_scale: 2.,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap()
        .on_complete(&mut world, move |_| ended.lock().unwrap().push("short end"))
        .unwrap();
    for &delta in steps {
        runtime::advance(
            &mut world,
            delta,
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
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
            TweenClip::delay(0.5)
                .unwrap()
                .append(TweenClip::callback(move |_| {
                    marker.lock().unwrap().push((index, "marker"))
                }))
                .unwrap()
                .play(&mut world)
                .unwrap()
                .on_complete(&mut world, move |_| {
                    end.lock().unwrap().push((index, "end"))
                })
                .unwrap();
        }
        for step in steps {
            runtime::advance(
                &mut world,
                step,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert!(runtime::dispatch(&mut world).is_empty());
        }
        assert_eq!(
            *calls.lock().unwrap(),
            [(0, "marker"), (0, "end"), (1, "marker"), (1, "end")]
        );
    }
}
