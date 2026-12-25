//! The reader's system-wide text size and reduced-motion settings.
//!
//! Like the pointer conventions, they change only in another app, so they
//! are read when the app starts or resumes and whenever one of its windows
//! gains focus. Windows states reduced motion as its client-area animation
//! setting and the text size as its accessibility text scale; macOS states
//! reduced motion and offers apps no system text size; iOS states both, the
//! text size as the Dynamic Type size of body text; Android states its font
//! scale and whether animators run; a browser answers
//! `prefers-reduced-motion` and the size its reader chose for `medium` text.
//! Linux states neither in a place every desktop shares, so there the
//! project's defaults stand.

use acacia_app::FrameDemand;
use acacia_ecs::World;
use acacia_window::SystemPreferences;
use winit::event_loop::ActiveEventLoop;

use super::AcaciaApp;

#[cfg(target_os = "android")]
mod android;

impl AcaciaApp {
    /// Read the reader's settings again: the app started or resumed, or one
    /// of its windows gained focus.
    pub(super) fn refresh_system_preferences(&mut self, event_loop: &ActiveEventLoop) {
        publish(&mut self.app.world, read(event_loop));
    }
}

/// Hand the app `preferences` when they differ from the ones it holds, and
/// ask for a frame that shows them.
pub(super) fn publish(world: &mut World, preferences: SystemPreferences) {
    if world
        .get_resource::<SystemPreferences>()
        .is_some_and(|current| *current == preferences)
    {
        return;
    }
    world.insert_resource(preferences);
    if let Some(demand) = world.get_resource::<FrameDemand>() {
        demand.request_frame();
    }
}

/// The reader's settings as this platform states them.
fn read(event_loop: &ActiveEventLoop) -> SystemPreferences {
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::ActiveEventLoopExtAndroid;
        android::read(event_loop.android_app())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = event_loop;
        native()
    }
}

/// Windows turns off client-area animations for a reader who asked for less
/// motion, and keeps the text scale as a percentage in the accessibility
/// key, which is absent until the reader moves it from 100.
#[cfg(target_os = "windows")]
fn native() -> SystemPreferences {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

    let mut animations: windows_sys::core::BOOL = 1;
    // SAFETY: `SPI_GETCLIENTAREAANIMATION` writes one `BOOL` through the
    // pointer, which points at one.
    let answered = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animations).cast(), 0) };
    let reduced_motion = (answered != 0).then_some(animations == 0);

    let key: Vec<u16> = "Software\\Microsoft\\Accessibility\0".encode_utf16().collect();
    let name: Vec<u16> = "TextScaleFactor\0".encode_utf16().collect();
    let mut percent: u32 = 0;
    let mut size = core::mem::size_of::<u32>() as u32;
    // SAFETY: both names are NUL-terminated UTF-16, `percent` holds the
    // `size` bytes a `REG_DWORD` takes, and the type is not asked for.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            core::ptr::null_mut(),
            (&raw mut percent).cast(),
            &raw mut size,
        )
    };
    let text_scale = match status {
        ERROR_SUCCESS => windows_text_scale(percent),
        ERROR_FILE_NOT_FOUND => Some(1.0),
        _ => None,
    };
    SystemPreferences {
        text_scale,
        reduced_motion,
    }
}

/// AppKit states whether the reader asked for less motion; the text size a
/// reader sets in System Settings reaches only Apple's own apps.
#[cfg(target_os = "macos")]
fn native() -> SystemPreferences {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{class, msg_send};
    let workspace: &AnyClass = class!(NSWorkspace);
    // SAFETY: `+[NSWorkspace sharedWorkspace]` takes no arguments and answers
    // the app's one workspace, which lives as long as the app.
    let shared: *mut AnyObject = unsafe { msg_send![workspace, sharedWorkspace] };
    if shared.is_null() {
        return SystemPreferences::default();
    }
    // SAFETY: `-[NSWorkspace accessibilityDisplayShouldReduceMotion]` takes
    // no arguments and answers a `BOOL`.
    let reduced: bool = unsafe { msg_send![shared, accessibilityDisplayShouldReduceMotion] };
    SystemPreferences {
        text_scale: None,
        reduced_motion: Some(reduced),
    }
}

/// UIKit states whether the reader asked for less motion, and scales the
/// 17-point body text of the default Dynamic Type size to the reader's size.
#[cfg(target_os = "ios")]
fn native() -> SystemPreferences {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{class, msg_send};
    /// The points of body text at the default Dynamic Type size.
    const BODY_POINTS: f64 = 17.0;
    #[link(name = "UIKit", kind = "framework")]
    unsafe extern "C" {
        fn UIAccessibilityIsReduceMotionEnabled() -> Bool;
    }
    // SAFETY: reads a system setting and takes no arguments.
    let reduced = unsafe { UIAccessibilityIsReduceMotionEnabled() }.as_bool();
    let metrics: &AnyClass = class!(UIFontMetrics);
    // SAFETY: `+[UIFontMetrics defaultMetrics]` takes no arguments and
    // answers the metrics of body text, which UIKit keeps alive.
    let body: *mut AnyObject = unsafe { msg_send![metrics, defaultMetrics] };
    let text_scale = if body.is_null() {
        None
    } else {
        // SAFETY: `-[UIFontMetrics scaledValueForValue:]` takes and answers
        // a `CGFloat`, a double on every 64-bit iOS target.
        let scaled: f64 = unsafe { msg_send![body, scaledValueForValue: BODY_POINTS] };
        Some((scaled / BODY_POINTS) as f32)
    };
    SystemPreferences {
        text_scale,
        reduced_motion: Some(reduced),
    }
}

/// The browser answers `prefers-reduced-motion`, and the size of `medium`
/// text is the default font size its reader chose, which page zoom leaves
/// alone.
#[cfg(target_arch = "wasm32")]
fn native() -> SystemPreferences {
    /// The pixels of `medium` text where the reader chose no other size.
    const MEDIUM_PIXELS: f32 = 16.0;
    let Some(window) = web_sys::window() else {
        return SystemPreferences::default();
    };
    let reduced_motion = window
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|query| query.matches());
    SystemPreferences {
        text_scale: browser_medium_pixels(&window).map(|pixels| pixels / MEDIUM_PIXELS),
        reduced_motion,
    }
}

/// The pixels the browser gives `medium` text, measured on a hidden element
/// that is removed again at once. The probe is styled through its style
/// object, which a page whose content security policy refuses inline style
/// attributes still allows, and takes a family of its own, since a browser
/// makes `medium` smaller where the family is exactly `monospace`.
#[cfg(target_arch = "wasm32")]
fn browser_medium_pixels(window: &web_sys::Window) -> Option<f32> {
    use wasm_bindgen::JsCast;
    let document = window.document()?;
    let body = document.body()?;
    let probe: web_sys::HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
    let style = probe.style();
    for (property, value) in [
        ("position", "absolute"),
        ("visibility", "hidden"),
        ("font-family", "serif"),
        ("font-size", "medium"),
    ] {
        style.set_property(property, value).ok()?;
    }
    body.append_child(&probe).ok()?;
    let size = window
        .get_computed_style(&probe)
        .ok()
        .flatten()
        .and_then(|style| style.get_property_value("font-size").ok());
    probe.remove();
    size?.strip_suffix("px")?.parse().ok()
}

/// Elsewhere the platform states neither setting.
#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
fn native() -> SystemPreferences {
    SystemPreferences::default()
}

/// The text scale a Windows `TextScaleFactor` percentage states. Windows
/// offers 100 to 225; another value states nothing.
#[cfg(any(target_os = "windows", test))]
pub(super) fn windows_text_scale(percent: u32) -> Option<f32> {
    (100..=225).contains(&percent).then(|| percent as f32 / 100.0)
}
