use super::*;
use crate::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowState};

fn image(width: u16, height: u16, hotspot: [u16; 2]) -> WindowCursorImage {
    let rgba = vec![255; usize::from(width) * usize::from(height) * 4];
    WindowCursorImage::new(rgba.into(), width, height, hotspot).expect("a showable picture")
}

fn set_image(image: WindowCursorImage) -> WindowCommand {
    WindowCommand::SetCursorImage {
        id: PRIMARY_WINDOW_ID,
        image,
    }
}

fn set_icon(icon: CursorIcon) -> WindowCommand {
    WindowCommand::SetCursorIcon {
        id: PRIMARY_WINDOW_ID,
        icon,
    }
}

/// What no platform would draw is refused where the picture is built, so a
/// backend never has to explain an empty, oversized or torn cursor.
#[test]
fn a_cursor_picture_no_platform_would_show_is_refused() {
    let pixels = |count: usize| -> std::sync::Arc<[u8]> { vec![0; count * 4].into() };
    assert!(WindowCursorImage::new(pixels(0), 0, 4, [0, 0]).is_none());
    assert!(WindowCursorImage::new(pixels(0), 4, 0, [0, 0]).is_none());
    assert!(WindowCursorImage::new(pixels(257 * 4), 257, 4, [0, 0]).is_none());
    assert!(WindowCursorImage::new(pixels(4 * 257), 4, 257, [0, 0]).is_none());
    assert!(
        WindowCursorImage::new(pixels(15), 4, 4, [0, 0]).is_none(),
        "one pixel short is a torn picture"
    );
    assert!(WindowCursorImage::new(pixels(256 * 256), 256, 256, [0, 0]).is_some());
}

/// A hotspot off the picture would point from somewhere the player cannot
/// see, so it moves to the nearest edge instead.
#[test]
fn a_hotspot_stays_on_its_picture() {
    assert_eq!(image(8, 4, [3, 2]).hotspot, [3, 2]);
    assert_eq!(image(8, 4, [100, 4]).hotspot, [7, 3]);
}

#[test]
fn a_cursor_picture_is_asked_of_one_window() {
    let id = crate::WindowId(7);
    let mut cmds = WindowCommands::default();
    cmds.set_cursor_image_for(id, image(2, 2, [0, 0]));
    assert_eq!(
        cmds.queue,
        vec![WindowCommand::SetCursorImage {
            id,
            image: image(2, 2, [0, 0]),
        }]
    );
}

/// A picture is a custom image to the platform, never a reset to its own
/// cursor: an icon is how a pointer goes back to that.
#[test]
fn a_cursor_picture_is_a_custom_image_operation() {
    assert_eq!(
        set_image(image(2, 2, [0, 0])).pointer_operation(),
        Some(PointerOperation::CustomImage { reset: false })
    );
}

#[test]
fn a_picture_and_an_icon_replace_each_other() {
    let mut state = WindowState::default();
    state.record_pointer_command(&set_icon(CursorIcon::Text));
    state.record_pointer_command(&set_image(image(2, 2, [1, 1])));
    assert_eq!(state.cursor_image, Some(image(2, 2, [1, 1])));
    assert_eq!(state.cursor_icon, CursorIcon::Default);

    state.record_pointer_command(&set_icon(CursorIcon::Pointer));
    assert_eq!(state.cursor_image, None);
    assert_eq!(state.cursor_icon, CursorIcon::Pointer);
    assert!(state.cursor_visible);
}

/// A picture shows a pointer the `Hidden` shape hid, as any other shape
/// would, and leaves alone one that was hidden for another reason.
#[test]
fn a_picture_reveals_only_the_pointer_a_hidden_shape_hid() {
    let mut state = WindowState::default();
    state.record_pointer_command(&set_icon(CursorIcon::Hidden));
    assert!(!state.cursor_visible);
    state.record_pointer_command(&set_image(image(2, 2, [0, 0])));
    assert!(state.cursor_visible, "the shape that hid it is gone");

    state.record_pointer_command(&WindowCommand::SetCursorVisible {
        id: PRIMARY_WINDOW_ID,
        visible: false,
    });
    state.record_pointer_command(&set_image(image(4, 4, [0, 0])));
    assert!(
        !state.cursor_visible,
        "a pointer hidden on purpose stays hidden under a new picture"
    );
}

/// An icon shows a pointer only the `Hidden` shape hid, and leaves alone one
/// that was hidden for another reason.
#[test]
fn an_icon_reveals_only_the_pointer_a_hidden_shape_hid() {
    let mut state = WindowState::default();
    state.record_pointer_command(&WindowCommand::SetCursorVisible {
        id: PRIMARY_WINDOW_ID,
        visible: false,
    });
    state.record_pointer_command(&set_icon(CursorIcon::Text));
    assert!(
        !state.cursor_visible,
        "a pointer hidden on purpose stays hidden under a new shape"
    );

    state.record_pointer_command(&set_icon(CursorIcon::Hidden));
    state.record_pointer_command(&set_icon(CursorIcon::Pointer));
    assert!(state.cursor_visible, "the shape that hid it is gone");
}

fn set_visible(visible: bool) -> WindowCommand {
    WindowCommand::SetCursorVisible {
        id: PRIMARY_WINDOW_ID,
        visible,
    }
}

/// A window never holds the `Hidden` shape with a visible pointer: showing
/// the pointer leaves the default shape, and a pointer with any other shape
/// keeps it through being hidden and shown.
#[test]
fn showing_the_pointer_takes_the_window_out_of_the_hidden_shape() {
    let mut state = WindowState::default();
    state.record_pointer_command(&set_icon(CursorIcon::Hidden));
    state.record_pointer_command(&set_visible(false));
    assert_eq!(
        state.cursor_icon,
        CursorIcon::Hidden,
        "hiding a hidden pointer changes nothing"
    );

    state.record_pointer_command(&set_visible(true));
    assert!(state.cursor_visible);
    assert_eq!(state.cursor_icon, CursorIcon::Default);

    state.record_pointer_command(&set_icon(CursorIcon::Text));
    state.record_pointer_command(&set_visible(false));
    state.record_pointer_command(&set_visible(true));
    assert_eq!(state.cursor_icon, CursorIcon::Text);
}

/// A request for the `Hidden` shape that still stands hides the pointer
/// again after something else showed it: the window reports the default
/// shape, so the same request counts as a change.
#[test]
fn a_standing_hidden_request_hides_a_pointer_that_was_shown() {
    let hidden = acacia_input_core::cursor::CursorRequest::Icon(CursorIcon::Hidden);
    let mut world = World::new();
    world.insert_resource(WindowCommands::default());
    world.insert_resource(WindowState::default());
    let mut cursor = CursorState::new();
    cursor.set_window_appearance(PRIMARY_WINDOW_ID.0, Some(&hidden), false);
    world.insert_resource(cursor);

    sync_input_cursor_commands(&mut world);
    let asked = std::mem::take(&mut world.resource_mut::<WindowCommands>().queue);
    assert_eq!(asked, vec![set_icon(CursorIcon::Hidden)]);
    world.resource_mut::<WindowState>().record_pointer_command(&asked[0]);
    report_input_cursor(&mut world);
    assert!(!world.resource::<CursorState>().visible);

    world
        .resource_mut::<WindowState>()
        .record_pointer_command(&set_visible(true));
    report_input_cursor(&mut world);
    assert!(world.resource::<CursorState>().visible);

    assert!(
        world
            .resource_mut::<CursorState>()
            .set_window_appearance(PRIMARY_WINDOW_ID.0, Some(&hidden), false),
        "the window no longer holds the shape the request asks for"
    );
    sync_input_cursor_commands(&mut world);
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![set_icon(CursorIcon::Hidden)]
    );
}

/// A window with no state to compare against gets the shape the input API
/// resolved for it once, when the API changed it.
#[test]
fn a_window_without_state_gets_a_shape_only_when_the_input_api_changed_it() {
    let mut world = World::new();
    world.insert_resource(WindowCommands::default());
    let mut cursor = CursorState::new();
    cursor.set_window_appearance(
        5,
        Some(&acacia_input_core::cursor::CursorRequest::Icon(CursorIcon::Text)),
        false,
    );
    world.insert_resource(cursor);

    sync_input_cursor_commands(&mut world);
    sync_input_cursor_commands(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetCursorIcon {
            id: crate::WindowId(5),
            icon: CursorIcon::Text,
        }]
    );
}

/// The input API learns what each window applied, so the next request starts
/// from the window's cursor rather than from one it refused.
#[test]
fn the_input_api_learns_the_cursor_each_window_holds() {
    let primary = WindowState {
        cursor_visible: false,
        cursor_grab: acacia_core::CursorLockMode::Locked,
        cursor_icon: CursorIcon::Text,
        ..WindowState::default()
    };
    let mut windows = crate::Windows::from_primary(primary.clone());
    let tool = windows.create(&crate::WindowDescriptor::default());
    windows.get_mut(tool).expect("tool window").cursor_icon = CursorIcon::Pointer;
    let mut world = World::new();
    world.insert_resource(primary);
    world.insert_resource(windows);
    world.insert_resource(CursorState::new());

    report_input_cursor(&mut world);

    let cursor = world.resource::<CursorState>();
    assert!(!cursor.visible);
    assert_eq!(cursor.lock_mode, acacia_core::CursorLockMode::Locked);
    let icon = |window: u64| cursor.window_appearance(window).map(|state| state.icon);
    assert_eq!(icon(PRIMARY_WINDOW_ID.0), Some(CursorIcon::Text));
    assert_eq!(icon(tool.0), Some(CursorIcon::Pointer));
}

/// A cursor lock counts once the window applies it, in each mode: queued
/// and not yet applied, it reaches neither the window's state nor the input
/// API; applied, it reaches both.
#[test]
fn a_cursor_lock_counts_once_the_window_applies_it() {
    use acacia_core::CursorLockMode;

    let mut world = World::new();
    world.insert_resource(WindowState::default());
    world.insert_resource(WindowCommands::default());
    world.insert_resource(CursorState::new());
    for (mode, visible) in [
        (CursorLockMode::Locked, false),
        (CursorLockMode::Confined, true),
        (CursorLockMode::None, true),
    ] {
        let grab = WindowCommand::SetCursorGrab {
            id: PRIMARY_WINDOW_ID,
            mode,
        };
        let show = WindowCommand::SetCursorVisible {
            id: PRIMARY_WINDOW_ID,
            visible,
        };
        let applied = world.resource::<WindowState>().cursor_grab;
        world
            .resource_mut::<WindowCommands>()
            .queue
            .extend([grab.clone(), show.clone()]);
        report_input_cursor(&mut world);
        assert_eq!(world.resource::<WindowState>().cursor_grab, applied);
        assert_eq!(world.resource::<CursorState>().lock_mode, applied);

        let state = world.resource_mut::<WindowState>();
        state.record_pointer_command(&grab);
        state.record_pointer_command(&show);
        report_input_cursor(&mut world);

        assert_eq!(world.resource::<WindowState>().cursor_grab, mode);
        let cursor = world.resource::<CursorState>();
        assert_eq!(cursor.lock_mode, mode);
        assert_eq!(cursor.visible, visible);
    }
}

#[test]
fn window_without_state_emits_command_immediately_when_dirty_and_skips_when_clean() {
    let mut world = World::new();
    world.insert_resource(WindowCommands::default());
    let mut cursor = CursorState::new();
    cursor.set_window_appearance(
        5,
        Some(&acacia_input_core::cursor::CursorRequest::Icon(CursorIcon::Text)),
        false,
    );
    world.insert_resource(cursor);

    sync_input_cursor_commands(&mut world);
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![WindowCommand::SetCursorIcon {
            id: crate::WindowId(5),
            icon: CursorIcon::Text,
        }]
    );

    world.resource_mut::<WindowCommands>().queue.clear();
    sync_input_cursor_commands(&mut world);
    assert!(world.resource::<WindowCommands>().queue.is_empty());
}
