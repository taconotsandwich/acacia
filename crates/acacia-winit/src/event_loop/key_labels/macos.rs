//! Key labels from the macOS keyboard layout: the character each
//! writing-system key shows under the selected input source, through
//! `UCKeyTranslate`, read again each time the user selects another source.

use std::ffi::{c_ulong, c_void};
use std::sync::{Arc, Mutex};

use acacia_input_core::key_labels::KeyLabels;
use winit::keyboard::KeyCode;
use winit::platform::scancode::PhysicalKeyExtScancode;

use super::super::input::{SharedInputQueue, WinitInputQueue};
use super::labels_from;

type CFTypeRef = *const c_void;

/// A Text Input Sources input source, a Core Foundation object.
type InputSourceRef = *const c_void;

/// The `uchr` key layout data of an input source.
#[repr(C)]
struct KeyboardLayout {
    _private: [u8; 0],
}

/// `kUCKeyActionDisplay`: the character a key shows.
const KEY_ACTION_DISPLAY: u16 = 3;
/// `kUCKeyTranslateNoDeadKeysMask`: a dead key gives its own character.
const NO_DEAD_KEYS: u32 = 1;
/// `CFNotificationSuspensionBehaviorDeliverImmediately`.
const DELIVER_IMMEDIATELY: isize = 4;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: CFTypeRef;
    static kTISNotifySelectedKeyboardInputSourceChanged: CFTypeRef;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> InputSourceRef;
    fn TISGetInputSourceProperty(source: InputSourceRef, key: CFTypeRef) -> CFTypeRef;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const KeyboardLayout,
        virtual_key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_length: c_ulong,
        actual_length: *mut c_ulong,
        text: *mut u16,
    ) -> i32;
}

type NotificationCallback = extern "C" fn(CFTypeRef, *mut c_void, CFTypeRef, CFTypeRef, CFTypeRef);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: CFTypeRef);
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFNotificationCenterGetDistributedCenter() -> CFTypeRef;
    fn CFNotificationCenterAddObserver(
        center: CFTypeRef,
        observer: *const c_void,
        callback: NotificationCallback,
        name: CFTypeRef,
        object: CFTypeRef,
        suspension: isize,
    );
}

/// One reference to a Core Foundation object, released when dropped.
struct Owned(CFTypeRef);

impl Owned {
    fn new(object: CFTypeRef) -> Option<Self> {
        (!object.is_null()).then_some(Self(object))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the value owns one reference to the object.
        unsafe { CFRelease(self.0) };
    }
}

/// Installs the selected layout's labels in `queue`, and installs them
/// again each time the user selects another input source. Called on the
/// main thread, whose run loop delivers the notification.
pub(in crate::event_loop) fn watch(queue: &SharedInputQueue) {
    install_selected(queue);
    // The observer lives as long as the process, as the event loop does.
    let observer = Arc::into_raw(Arc::clone(queue)).cast::<c_void>();
    // SAFETY: the callback has the notification callback's signature, the
    // name is the framework's constant, and the observer is never freed.
    unsafe {
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDistributedCenter(),
            observer,
            selected_source_changed,
            kTISNotifySelectedKeyboardInputSourceChanged,
            std::ptr::null(),
            DELIVER_IMMEDIATELY,
        );
    }
}

extern "C" fn selected_source_changed(
    _center: CFTypeRef,
    observer: *mut c_void,
    _name: CFTypeRef,
    _object: CFTypeRef,
    _info: CFTypeRef,
) {
    // SAFETY: `watch` registered the queue it leaked as the observer.
    let queue = unsafe { &*observer.cast::<Mutex<WinitInputQueue>>() };
    install_selected(queue);
}

/// On the main thread, which `LMGetKbdType` requires.
fn install_selected(queue: &Mutex<WinitInputQueue>) {
    // SAFETY: the copy returns a new reference or null.
    let Some(source) = Owned::new(unsafe { TISCopyCurrentKeyboardLayoutInputSource() }) else {
        return;
    };
    // SAFETY: called on the main thread.
    let keyboard_type = u32::from(unsafe { LMGetKbdType() });
    if let Some(labels) = source_labels(&source, keyboard_type) {
        queue
            .lock()
            .expect("input queue lock poisoned")
            .install_key_labels(labels);
    }
}

/// The labels of `source`'s key layout for `keyboard_type`, or None for a
/// source with no Unicode key layout.
fn source_labels(source: &Owned, keyboard_type: u32) -> Option<KeyLabels> {
    // SAFETY: the source is live; the property is a CFData it owns, or null.
    let data = unsafe { TISGetInputSourceProperty(source.0, kTISPropertyUnicodeKeyLayoutData) };
    if data.is_null() {
        return None;
    }
    // SAFETY: the data is live while the source is.
    let layout = unsafe { CFDataGetBytePtr(data) }.cast::<KeyboardLayout>();
    // SAFETY: the layout data lives as long as the source.
    Some(labels_from(|code| unsafe {
        key_text(layout, keyboard_type, code)
    }))
}

/// The text `code` shows under `layout` with no modifier held.
///
/// # Safety
///
/// `layout` points at live `uchr` data.
unsafe fn key_text(
    layout: *const KeyboardLayout,
    keyboard_type: u32,
    code: KeyCode,
) -> Option<String> {
    let virtual_key = u16::try_from(code.to_scancode()?).ok()?;
    let mut dead_key_state = 0;
    let mut text = [0u16; 8];
    let mut length: c_ulong = 0;
    // SAFETY: the caller keeps `layout` live, and the buffers are locals of
    // the given lengths.
    let status = unsafe {
        UCKeyTranslate(
            layout,
            virtual_key,
            KEY_ACTION_DISPLAY,
            0,
            keyboard_type,
            NO_DEAD_KEYS,
            &mut dead_key_state,
            text.len() as c_ulong,
            &mut length,
            text.as_mut_ptr(),
        )
    };
    let length = usize::try_from(length).ok()?.min(text.len());
    (status == 0).then(|| String::from_utf16_lossy(&text[..length]))
}

#[cfg(test)]
#[path = "../../tests/event_loop/key_labels/macos.rs"]
mod tests;
