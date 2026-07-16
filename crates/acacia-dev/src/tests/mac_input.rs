use super::*;

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct MacPoint {
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateMouseEvent(
        source: *mut std::ffi::c_void,
        mouse_type: u32,
        mouse_cursor_position: MacPoint,
        mouse_button: u32,
    ) -> *mut std::ffi::c_void;
    fn CGEventCreateKeyboardEvent(
        source: *mut std::ffi::c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut std::ffi::c_void;
    fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    fn CFRelease(cf: *const std::ffi::c_void);
}

#[cfg(target_os = "macos")]
const MAC_EVENT_TAP_HID: u32 = 0;
const MAC_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const MAC_EVENT_LEFT_MOUSE_UP: u32 = 2;
const MAC_EVENT_MOUSE_MOVED: u32 = 5;
#[cfg(target_os = "macos")]
const MAC_MOUSE_BUTTON_LEFT: u32 = 0;

#[cfg(target_os = "macos")]
fn post_macos_mouse_event(kind: u32, x: f64, y: f64) {
    unsafe {
        let event = CGEventCreateMouseEvent(
            std::ptr::null_mut(),
            kind,
            MacPoint { x, y },
            MAC_MOUSE_BUTTON_LEFT,
        );
        assert!(!event.is_null(), "CGEventCreateMouseEvent returned null");
        CGEventPost(MAC_EVENT_TAP_HID, event);
        CFRelease(event);
    }
}

#[cfg(not(target_os = "macos"))]
fn post_macos_mouse_event(_kind: u32, _x: f64, _y: f64) {
    panic!("macOS mouse events are unavailable on this platform");
}

#[cfg(target_os = "macos")]
fn post_macos_key_event(key_code: u16, down: bool, flags: u32) {
    unsafe {
        let event = CGEventCreateKeyboardEvent(std::ptr::null_mut(), key_code, down);
        assert!(!event.is_null(), "CGEventCreateKeyboardEvent returned null");
        CGEventSetFlags(event, u64::from(flags));
        CGEventPost(MAC_EVENT_TAP_HID, event);
        CFRelease(event);
    }
}

#[cfg(not(target_os = "macos"))]
fn post_macos_key_event(_key_code: u16, _down: bool, _flags: u32) {
    panic!("macOS key events are unavailable on this platform");
}

pub(super) fn macos_mouse_move(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_MOUSE_MOVED, x, y);
}

pub(super) fn macos_mouse_down(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_DOWN, x, y);
}

pub(super) fn macos_mouse_up(x: f64, y: f64) {
    post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_UP, x, y);
}

pub(super) fn macos_key_down(key_code: u16) {
    post_macos_key_event(key_code, true, 0);
}

pub(super) fn macos_key_up(key_code: u16) {
    post_macos_key_event(key_code, false, 0);
}

pub(super) fn macos_key_chord(modifiers: &[u32], key_code: u16) {
    let flags = modifiers.iter().fold(0, |flags, modifier| flags | modifier);
    post_macos_key_event(key_code, true, flags);
    std::thread::sleep(Duration::from_millis(80));
    post_macos_key_event(key_code, false, flags);
}
