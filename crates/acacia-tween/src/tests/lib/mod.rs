use super::*;

#[test]
fn plugin_default_capacity() {
    assert_eq!(TweenPlugin::default().capacity, TweenCapacity::default());
}

#[test]
fn build_initializes_the_shared_runtime_and_delivery_queue() {
    let mut app = App::new();
    TweenPlugin { capacity: 64.into() }.build(&mut app);
    assert_eq!(app.world.resource::<runtime::Tween>().capacity(), 128);
    assert!(app.world.get_resource::<TweenRegistry>().is_some());
    assert!(app.world.get_resource::<acacia_events::EngineEventQueue>().is_some());
}

#[test]
fn repeated_initialization_preserves_capacity_and_active_playback() {
    let mut app = App::new();
    TweenPlugin::initialize(&mut app.world, 8).unwrap();
    let handle = crate::engine::clip_play(&TweenClip::delay(1.0).unwrap(), &mut app.world).unwrap();
    TweenPlugin { capacity: 8.into() }.build(&mut app);
    assert_eq!(
        TweenPlugin::initialize(&mut app.world, 64),
        Err(TweenError::InitializationMismatch)
    );
    assert_eq!(app.world.resource::<runtime::Tween>().capacity(), 16);
    assert!(crate::engine::handle_is_active(&handle, &app.world));
    assert!(TweenPlugin::initialize(&mut app.world, 0).is_err());
}
