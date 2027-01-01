use super::*;
use crate::{WindowEvents, WindowState, Windows};
use acacia_input_core::window_feed::WindowFramesFeed;

fn mouse(frames: &WindowInputFrames, id: WindowId) -> &WindowPointer {
    frames
        .get(id)
        .and_then(|frame| frame.pointer(PointerId::MOUSE))
        .expect("mouse")
}

#[test]
fn a_pointer_keeps_where_it_stood_when_the_frame_began() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Right, true),
    ]);
    frames.begin_frame();
    frames.ingest(&moved(PRIMARY_WINDOW_ID, 30.0, 40.0));
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Right, false));

    let start = mouse(&frames, PRIMARY_WINDOW_ID).frame_start();
    assert_eq!(start.position, [10.0, 20.0]);
    assert_eq!(start.buttons.iter().collect::<Vec<_>>(), vec![PointerButton::Right]);
    let now = mouse(&frames, PRIMARY_WINDOW_ID).sample();
    assert_eq!(now.position, [30.0, 40.0]);
    assert!(now.buttons.is_empty());
}

/// A host with no platform event loop begins each frame in one call: what its
/// window reported since the last one, then the input it makes itself.
#[test]
fn a_host_advances_the_frames_with_what_its_window_reported_then_its_own_input() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(frames_with(&[button(PRIMARY_WINDOW_ID, PointerButton::Right, true)]));
    let mut events = WindowEvents::default();
    let reported = moved(PRIMARY_WINDOW_ID, 10.0, 20.0);
    events.push(reported.id, reported.kind);
    world.insert_resource(events);

    advance_window_input_frames(&mut world, [moved(PRIMARY_WINDOW_ID, 30.0, 40.0)]);

    assert!(world.resource::<WindowEvents>().queue.is_empty());
    let frames = world.resource::<WindowInputFrames>();
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert_eq!(
        pointer.sample().position,
        [30.0, 40.0],
        "the host's own input comes last"
    );
    assert!(pointer.sample().buttons.contains(PointerButton::Right));
    assert!(
        pointer.frame_start().buttons.contains(PointerButton::Right),
        "the press belongs to the frame before"
    );
}

#[test]
fn a_world_without_input_frames_still_empties_its_events() {
    let mut world = acacia_ecs::World::new();
    let mut events = WindowEvents::default();
    events.push(PRIMARY_WINDOW_ID, WindowEventKind::Focused(true));
    world.insert_resource(events);

    advance_window_input_frames(&mut world, []);

    assert!(world.resource::<WindowEvents>().queue.is_empty());
    assert!(world.get_resource::<WindowInputFrames>().is_none());
}

/// The feed holds one frame per window, with that window's scale and the
/// held buttons as the mask `acacia-input` decodes: left 0x01, right 0x02,
/// middle 0x04, back 0x08, forward 0x10.
#[test]
fn the_feed_carries_each_window_frame_with_its_scale_and_held_buttons() {
    let mut frames = frames_with(&[moved(SECONDARY, 4.0, 6.0)]);
    let mut windows = Windows::default();
    windows.insert(WindowState {
        id: SECONDARY,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let mut world = acacia_ecs::World::new();
    world.insert_resource(windows);

    let buttons = [
        (PointerButton::Right, 0x02),
        (PointerButton::Left, 0x03),
        (PointerButton::Middle, 0x07),
        (PointerButton::Back, 0x0f),
        (PointerButton::Forward, 0x1f),
    ];
    for (held, mask) in buttons {
        frames.ingest(&button(SECONDARY, held, true));
        world.insert_resource(frames.clone());
        sync_window_input_feed(&mut world);

        let feed = world.resource::<WindowFramesFeed>();
        assert_eq!(feed.windows.len(), 1);
        let frame = &feed.windows[0];
        assert_eq!(frame.window, SECONDARY.value());
        assert_eq!(frame.scale_factor, 2.0);
        assert_eq!(frame.pointers.len(), 1);
        assert_eq!(frame.pointers[0].sample.position, [4.0, 6.0]);
        assert_eq!(frame.pointers[0].sample.buttons_mask, mask, "after pressing {held:?}");
    }
}

#[test]
fn the_feed_carries_the_platform_double_click_limits() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 4.0, 6.0)]);
    assert_eq!(frames.double_click(), crate::WindowDoubleClickConfig::default());
    let config = crate::WindowDoubleClickConfig {
        interval_secs: 0.9,
        slop_logical: 2.0,
    };
    frames.set_double_click(config);
    assert_eq!(frames.double_click(), config);

    let carried = |world: &acacia_ecs::World| {
        let limits = world.resource::<WindowFramesFeed>().double_click;
        (limits.interval_secs, limits.slop_logical)
    };
    let mut world = acacia_ecs::World::new();
    world.insert_resource(frames.clone());
    sync_window_input_feed(&mut world);
    assert_eq!(carried(&world), (0.9, 2.0));

    // A feed that already exists takes them too.
    frames.set_double_click(crate::WindowDoubleClickConfig::default());
    world.insert_resource(frames);
    sync_window_input_feed(&mut world);
    assert_eq!(carried(&world), (0.5, 5.0));
}
