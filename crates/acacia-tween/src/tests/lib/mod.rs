use super::*;

#[test]
fn plugin_default_capacity() {
    assert_eq!(TweenPlugin::default().capacity, 4096);
}

#[test]
fn build_initializes_the_shared_runtime_and_delivery_queue() {
    let mut app = App::new();
    TweenPlugin { capacity: 64 }.build(&mut app);
    assert_eq!(app.world.resource::<runtime::TweenRuntime>().capacity(), 64);
    assert!(app.world.get_resource::<TweenRegistry>().is_some());
    assert!(app.world.get_resource::<CompletionQueueFfi>().is_some());
}

#[test]
fn repeated_initialization_preserves_capacity_and_active_playback() {
    let mut app = App::new();
    TweenPlugin::initialize(&mut app.world, 8).unwrap();
    let handle = TweenClip::delay(1.0).unwrap().play(&mut app.world).unwrap();
    TweenPlugin { capacity: 64 }.build(&mut app);
    assert_eq!(app.world.resource::<runtime::TweenRuntime>().capacity(), 8);
    assert!(handle.is_active());
    assert!(TweenPlugin::initialize(&mut app.world, 0).is_err());
}
