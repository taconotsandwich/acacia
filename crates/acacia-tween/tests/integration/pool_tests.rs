use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenError, TweenOutcome, TweenPlugin, TweenSettings, runtime};

#[test]
fn capacity_exhaustion_does_not_replace_unrelated_playback() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let first = TweenClip::delay(1.0).unwrap().play(&mut world).unwrap();
    assert_eq!(
        TweenClip::delay(2.0).unwrap().play(&mut world).unwrap_err(),
        TweenError::CapacityExceeded
    );
    assert!(first.is_active(&world));
    assert_eq!(runtime::active_count(&world), 1);
}

#[test]
fn repeated_slot_reuse_keeps_every_retired_identity_stale() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let clip = TweenClip::delay(1.0).unwrap();
    let original = clip.play(&mut world).unwrap();
    original.kill(&mut world).unwrap();
    for _ in 0..1024 {
        let current = clip.play(&mut world).unwrap();
        assert_ne!(current, original);
        original.kill(&mut world).unwrap();
        assert!(current.is_active(&world));
        current.kill(&mut world).unwrap();
        assert!(runtime::dispatch(&mut world).is_empty());
    }
    assert_eq!(
        original
            .get_snapshot(&world)
            .unwrap()
            .result
            .unwrap()
            .outcome,
        TweenOutcome::Killed
    );
}

#[test]
fn invalid_definitions_do_not_claim_runtime_capacity() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    assert!(TweenClip::delay(f64::NAN).is_err());
    assert!(
        TweenClip::delay(0.0)
            .unwrap()
            .with(TweenSettings {
                repeat: acacia_tween::TweenRepeat::forever(acacia_tween::TweenCycleMode::Restart),
                ..Default::default()
            })
            .is_err()
    );
    assert_eq!(runtime::active_count(&world), 0);
}
