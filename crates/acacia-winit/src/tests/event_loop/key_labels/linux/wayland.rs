//! The compositor's keymap labels each key, in the layout it has in effect.

use std::ffi::{CStr, c_void};

use xkbcommon_dl::xkb_keymap_format;

use super::super::xkb::tests::keymap;
use super::*;

unsafe extern "C" {
    fn free(pointer: *mut c_void);
}

/// The keymap text a compositor sends for `layout`, ending in a NUL as it
/// does.
fn compositor_keymap(context: &Context, layout: &CStr) -> Vec<u8> {
    let keymap = keymap(context, layout);
    // SAFETY: the keymap is live; the text is a new allocation or null.
    let text =
        unsafe { (context.xkb.xkb_keymap_get_as_string)(keymap.raw, xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1) };
    assert!(!text.is_null(), "xkb writes the keymap");
    // SAFETY: the text is NUL-terminated, and freed once, after the copy.
    unsafe {
        let bytes = CStr::from_ptr(text).to_bytes_with_nul().to_vec();
        free(text.cast_mut().cast());
        bytes
    }
}

#[test]
fn wayland_keymap_labels_follow_the_keymap() {
    let mut keyboard = Keyboard::new(Context::new().expect("libxkbcommon is installed"));
    assert!(keyboard.take_labels().is_none(), "no keymap yet");

    let fr = compositor_keymap(&keyboard.context, c"fr");
    keyboard.keymap_text(&fr);
    let labels = keyboard.take_labels().expect("the keymap compiles");
    assert_eq!(labels.label("KeyW"), Some("Z"));
    assert!(keyboard.take_labels().is_none(), "nothing changed");

    keyboard.keymap_text(&fr[..fr.len() - 1]);
    let labels = keyboard
        .take_labels()
        .expect("keymap without trailing NUL still compiles");
    assert_eq!(labels.label("KeyW"), Some("Z"));

    let us_fr = compositor_keymap(&keyboard.context, c"us,fr");
    keyboard.keymap_text(&us_fr);
    let labels = keyboard.take_labels().expect("the keymap compiles");
    assert_eq!(labels.label("KeyW"), Some("W"));

    keyboard.set_layout(1);
    let labels = keyboard.take_labels().expect("the layout changed");
    assert_eq!(labels.label("KeyW"), Some("Z"));
    keyboard.set_layout(1);
    assert!(keyboard.take_labels().is_none(), "the same layout again");

    let (sock_a, _sock_b) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(sock_a).unwrap();
    let queue: EventQueue<Keyboard> = conn.new_event_queue();
    let qh = queue.handle();
    let wl_keyboard = WlKeyboard::inert(conn.backend().downgrade());
    keyboard.keymap_text(&us_fr);
    let _ = keyboard.take_labels();
    <Keyboard as Dispatch<WlKeyboard, ()>>::event(
        &mut keyboard,
        &wl_keyboard,
        wl_keyboard::Event::Modifiers {
            serial: 1,
            mods_depressed: 0,
            mods_latched: 0,
            mods_locked: 0,
            group: 0,
        },
        &(),
        &conn,
        &qh,
    );
    let labels = keyboard.take_labels().expect("modifiers group event updates layout");
    assert_eq!(labels.label("KeyW"), Some("W"));
}
