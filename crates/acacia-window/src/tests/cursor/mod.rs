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

fn set_icon(icon: WindowCursorIcon) -> WindowCommand {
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
    state.record_pointer_command(&set_icon(WindowCursorIcon::Text));
    state.record_pointer_command(&set_image(image(2, 2, [1, 1])));
    assert_eq!(state.cursor_image, Some(image(2, 2, [1, 1])));
    assert_eq!(state.cursor_icon, WindowCursorIcon::Default);

    state.record_pointer_command(&set_icon(WindowCursorIcon::Pointer));
    assert_eq!(state.cursor_image, None);
    assert_eq!(state.cursor_icon, WindowCursorIcon::Pointer);
    assert!(state.cursor_visible);
}

/// A picture shows a pointer the `Hidden` shape hid, as any other shape
/// would, and leaves alone one that was hidden for another reason.
#[test]
fn a_picture_reveals_only_the_pointer_a_hidden_shape_hid() {
    let mut state = WindowState::default();
    state.record_pointer_command(&set_icon(WindowCursorIcon::Hidden));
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
