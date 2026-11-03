//! The test driver itself: what it refuses to hide.

use super::*;

/// An editor that asks for the next frame on every update never goes idle.
/// The driver gives up after 16 frames and says so, rather than settling after
/// a fixed count and hiding the runaway.
#[test]
fn driver_fails_a_runaway_frame_demand_after_16_frames() {
    let (mut app, thread, _entity) = fixture();
    let frames = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = frames.clone();
    app.add_exclusive_system(acacia_ecs::Phase::Update, move |world| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        world.resource::<acacia_app::FrameDemand>().request_frame();
    });
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_until_idle(&mut app);
    }))
    .expect_err("a frame demand that never ends fails the driver");
    let message = failure
        .downcast_ref::<String>()
        .map(String::as_str)
        .unwrap_or_default();
    assert!(message.contains("after 16 frames"), "{message}");
    assert_eq!(frames.load(std::sync::atomic::Ordering::SeqCst), 16);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
