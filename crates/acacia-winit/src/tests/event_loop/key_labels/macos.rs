//! The macOS backend labels each key as the input source's layout does.

use super::*;

#[repr(C)]
struct CFDictionaryCallBacks {
    _private: [u8; 0],
}

const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyInputSourceID: CFTypeRef;
    fn TISCreateInputSourceList(properties: CFTypeRef, include_all_installed: u8) -> CFTypeRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: CFDictionaryCallBacks;
    static kCFTypeDictionaryValueCallBacks: CFDictionaryCallBacks;
    fn CFStringCreateWithBytes(
        allocator: CFTypeRef,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> CFTypeRef;
    fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const CFDictionaryCallBacks,
        value_callbacks: *const CFDictionaryCallBacks,
    ) -> CFTypeRef;
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFRetain(object: CFTypeRef) -> CFTypeRef;
}

/// The installed input source with id `id`, enabled or not.
fn installed_source(id: &str) -> Option<Owned> {
    // SAFETY: the bytes are a live UTF-8 slice of the given length.
    let id = Owned::new(unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            id.as_ptr(),
            id.len() as isize,
            CF_STRING_ENCODING_UTF8,
            0,
        )
    })?;
    // SAFETY: one live key and value, with the framework's callbacks.
    let filter = Owned::new(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            &kTISPropertyInputSourceID,
            &id.0,
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        )
    })?;
    // SAFETY: the filter is a live dictionary; the list is a new reference.
    let sources = Owned::new(unsafe { TISCreateInputSourceList(filter.0, 1) })?;
    // SAFETY: the list is live; the source it holds is retained before the
    // list is released.
    unsafe {
        (CFArrayGetCount(sources.0) > 0)
            .then(|| Owned(CFRetain(CFArrayGetValueAtIndex(sources.0, 0))))
    }
}

#[test]
fn french_layout_labels_key_w_as_z() {
    let source = installed_source("com.apple.keylayout.French").expect("macOS installs French");
    // Keyboard type 0 takes the layout's default key map; the live path
    // reads the keyboard's own type, on the main thread.
    let labels = source_labels(&source, 0).expect("French has a Unicode key layout");
    assert_eq!(labels.label("KeyW"), Some("Z"));
    assert_eq!(labels.label("KeyQ"), Some("A"));
    assert_eq!(labels.label("Digit1"), Some("&"));
}
