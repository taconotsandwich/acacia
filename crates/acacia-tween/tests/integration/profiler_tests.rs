use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenUpdatePhase, runtime};

#[test]
fn native_timeline_profiles_numeric_counts_without_changing_lifecycle() {
    let _ = acacia_profiler::scope::take_spans();
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 4).unwrap();
    let handle = TweenClip::delay(1.0).unwrap().play(&mut world).unwrap();
    runtime::advance(
        &mut world,
        1.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(!handle.is_active());
    let spans = acacia_profiler::scope::take_spans();
    assert!(spans.iter().any(|s| s.name == "tween_timeline"));
    assert!(spans.iter().any(|s| s.name == "tween_playbacks=0"));
    assert!(spans.iter().any(|s| s.name == "tween_retirements=1"));
}
