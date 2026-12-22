use crate::outcomes::reported_outcome;
use acacia_ecs::World;
use acacia_tween::engine::WorldTween;
use acacia_tween::{TweenClip, TweenError, TweenOutcome, TweenPlugin, TweenSettings, runtime};

#[test]
fn capacity_exhaustion_does_not_replace_unrelated_playback() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let first = acacia_tween::engine::clip_play(&TweenClip::delay(1.0).unwrap(), &mut world).unwrap();
    assert_eq!(
        acacia_tween::engine::clip_play(&TweenClip::delay(2.0).unwrap(), &mut world).unwrap_err(),
        TweenError::CapacityExceeded
    );
    assert!(acacia_tween::engine::handle_is_active(&first, &world));
    assert_eq!(WorldTween::active_count(&world), 1);
}

#[test]
fn repeated_slot_reuse_keeps_every_retired_identity_stale() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let clip = TweenClip::delay(1.0).unwrap();
    let original = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    acacia_tween::engine::handle_kill(&original, &mut world).unwrap();
    for _ in 0..1024 {
        let current = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        assert_ne!(current, original);
        acacia_tween::engine::handle_kill(&original, &mut world).unwrap();
        assert!(acacia_tween::engine::handle_is_active(&current, &world));
        acacia_tween::engine::handle_kill(&current, &mut world).unwrap();
        assert!(runtime::dispatch(&mut world).is_empty());
    }
    assert_eq!(reported_outcome(&mut world, &original), TweenOutcome::Killed);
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
    assert_eq!(WorldTween::active_count(&world), 0);
}
