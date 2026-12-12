use super::*;
use crate::{WindowState, Windows};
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
        assert_eq!(frame.window, SECONDARY.0);
        assert_eq!(frame.scale_factor, 2.0);
        assert_eq!(frame.pointers.len(), 1);
        assert_eq!(frame.pointers[0].sample.position, [4.0, 6.0]);
        assert_eq!(frame.pointers[0].sample.buttons_mask, mask, "after pressing {held:?}");
    }
}

#[test]
fn the_feed_carries_the_platform_pointer_conventions() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 4.0, 6.0)]);
    assert_eq!(frames.double_click(), crate::WindowDoubleClickConfig::default());
    assert!(frames.context_menu_on_press());
    let config = crate::WindowDoubleClickConfig {
        interval_secs: 0.9,
        slop_logical: 2.0,
    };
    frames.set_double_click(config);
    frames.set_context_menu_on_press(false);
    assert_eq!(frames.double_click(), config);
    assert!(!frames.context_menu_on_press());

    let carried = |world: &acacia_ecs::World| {
        let feed = world.resource::<WindowFramesFeed>();
        let limits = feed.double_click;
        (limits.interval_secs, limits.slop_logical, feed.context_menu_on_press)
    };
    let mut world = acacia_ecs::World::new();
    world.insert_resource(frames.clone());
    sync_window_input_feed(&mut world);
    assert_eq!(carried(&world), (0.9, 2.0, false));

    // A feed that already exists takes them too.
    frames.set_double_click(crate::WindowDoubleClickConfig::default());
    frames.set_context_menu_on_press(true);
    world.insert_resource(frames);
    sync_window_input_feed(&mut world);
    assert_eq!(carried(&world), (0.5, 5.0, true));
}
