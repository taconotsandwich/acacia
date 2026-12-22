use super::*;
use crate::{TweenClip, TweenOutcome, TweenPlugin, handle::tests::settled};

#[test]
fn repeated_abandoned_waits_share_playback_owned_subscriptions() {
    let mut world = acacia_ecs::World::new();
    let handle = crate::engine::clip_play(&TweenClip::delay(10.).unwrap(), &mut world).unwrap();
    let token = TweenCancellationToken::new();
    let same_token = token.clone();
    for _ in 0..4096 {
        drop(handle.wait_async(&mut world, Some(&token)).unwrap());
        drop(handle.wait_async(&mut world, Some(&same_token)).unwrap());
    }
    assert_eq!(token.0.lock().unwrap().playbacks.len(), 1);
    assert_eq!(Arc::strong_count(&token.0), 3); // two callers, one subscription
    let second = TweenCancellationToken::new();
    let mut wait = handle.wait_async(&mut world, Some(&second)).unwrap();
    second.cancel();
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert_eq!(settled(&mut wait).outcome, TweenOutcome::Canceled);
    assert!(token.0.lock().unwrap().playbacks.is_empty());
    assert_eq!(Arc::strong_count(&token.0), 2);
    assert_eq!(Arc::strong_count(&second.0), 1);
}

#[test]
fn shared_token_entries_release_independently_on_retirement_and_world_drop() {
    let mut world = acacia_ecs::World::new();
    let token = TweenCancellationToken::new();
    let mut handles: Vec<_> = (0..512)
        .map(|_| {
            let handle = crate::engine::clip_play(&TweenClip::delay(10.).unwrap(), &mut world).unwrap();
            let wait = handle.wait_async(&mut world, Some(&token)).unwrap();
            (handle, wait)
        })
        .collect();
    for index in (0..handles.len()).step_by(2).rev() {
        crate::engine::handle_complete(&handles[index].0, &mut world).unwrap();
    }
    assert_eq!(token.0.lock().unwrap().playbacks.len(), 256);
    drop(world);
    assert!(token.0.lock().unwrap().playbacks.is_empty());
    assert_eq!(Arc::strong_count(&token.0), 1);
    token.cancel();
    for (index, (_, wait)) in handles.iter_mut().enumerate() {
        assert_eq!(
            settled(wait).outcome,
            if index % 2 == 0 {
                TweenOutcome::Completed
            } else {
                TweenOutcome::SessionReset
            }
        );
    }
}
