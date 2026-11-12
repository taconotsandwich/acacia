//! The macOS backend labels each key as the input source's layout does.

use objc2_core_foundation::{CFArray, CFDictionary};

use super::*;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyInputSourceID: &'static CFString;
    /// A new reference to the list of sources matching `properties`, or null.
    fn TISCreateInputSourceList(
        properties: &CFDictionary,
        include_all_installed: u8,
    ) -> Option<NonNull<CFArray<CFType>>>;
}

/// The installed input source with id `id`, enabled or not.
fn installed_source(id: &str) -> Option<CFRetained<CFType>> {
    let id = CFString::from_str(id);
    // SAFETY: Text Input Sources defines the key before any code of this process runs and never
    // writes it.
    let key = unsafe { kTISPropertyInputSourceID };
    let filter = CFDictionary::from_slices(&[key], &[&*id]);
    // SAFETY: the filter maps an input source property to its value; the list is a new
    // reference, which `sources` takes over, or null.
    let sources = unsafe { CFRetained::from_raw(TISCreateInputSourceList(filter.as_ref(), 1)?) };
    sources.get(0)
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
