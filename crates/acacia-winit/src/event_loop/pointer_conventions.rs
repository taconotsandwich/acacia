//! The platform's pointer conventions: its double-click limits.
//!
//! How far apart two clicks may come, and how far the pointer may drift
//! between them, are user settings, read from the platform each frame so a
//! change applies at once: macOS and Windows state them, an X11 desktop
//! serves them as XSETTINGS, and KDE keeps them in its own file. Where none
//! is set, and on Android and the web, which keep theirs where this crate
//! does not reach, the common default stands.

use acacia_window::WindowDoubleClickConfig;

#[cfg(target_os = "linux")]
pub(super) mod linux;

/// Where the platform keeps its double-click limits.
#[derive(Default)]
pub(super) struct PointerConventions {
    /// The XSETTINGS of the X server the event loop connects to.
    #[cfg(all(target_os = "linux", feature = "x11"))]
    xsettings: Option<linux::x11::XSettings>,
}

impl PointerConventions {
    /// The conventions of the display `event_loop` connects to.
    #[cfg(all(target_os = "linux", feature = "x11"))]
    pub(super) fn watch(event_loop: &impl winit::raw_window_handle::HasDisplayHandle) -> Self {
        use winit::raw_window_handle::RawDisplayHandle;
        let xsettings = match event_loop.display_handle().map(|handle| handle.as_raw()) {
            Ok(RawDisplayHandle::Xlib(display)) => display.display.and_then(|pointer| {
                // SAFETY: the display is the event loop's, and the app reads
                // it only on the event loop's thread while the loop runs.
                unsafe { linux::x11::XSettings::new(pointer, display.screen) }
            }),
            _ => None,
        };
        Self { xsettings }
    }

    /// The double-click limits the platform sets, for a window drawn at
    /// `scale_factor`.
    pub(super) fn double_click(&self, scale_factor: f64) -> WindowDoubleClickConfig {
        native_double_click(self, scale_factor)
    }
}

/// AppKit states the interval; its drift limit is not a setting.
#[cfg(target_os = "macos")]
fn native_double_click(_: &PointerConventions, _: f64) -> WindowDoubleClickConfig {
    use objc2::runtime::AnyClass;
    use objc2::{class, msg_send};
    let event: &AnyClass = class!(NSEvent);
    // SAFETY: `+[NSEvent doubleClickInterval]` is a class property that
    // takes no arguments and answers an `NSTimeInterval`, a double.
    let interval: f64 = unsafe { msg_send![event, doubleClickInterval] };
    WindowDoubleClickConfig {
        interval_secs: interval,
        ..WindowDoubleClickConfig::default()
    }
}

/// Windows states the interval in milliseconds and the drift limit as the
/// physical rectangle centred on the first click.
#[cfg(target_os = "windows")]
fn native_double_click(_: &PointerConventions, scale_factor: f64) -> WindowDoubleClickConfig {
    /// `SM_CXDOUBLECLK` and `SM_CYDOUBLECLK`.
    const DOUBLE_CLICK_WIDTH: i32 = 36;
    const DOUBLE_CLICK_HEIGHT: i32 = 37;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDoubleClickTime() -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    // SAFETY: both read a system setting and take no pointers.
    let (millis, width, height) = unsafe {
        (
            GetDoubleClickTime(),
            GetSystemMetrics(DOUBLE_CLICK_WIDTH),
            GetSystemMetrics(DOUBLE_CLICK_HEIGHT),
        )
    };
    WindowDoubleClickConfig {
        interval_secs: f64::from(millis) / 1000.0,
        slop_logical: (f64::from(width.max(height)) * 0.5 / scale_factor.max(0.0001)) as f32,
    }
}

/// UIKit chains taps within a third of a second and ten points.
#[cfg(target_os = "ios")]
fn native_double_click(_: &PointerConventions, _: f64) -> WindowDoubleClickConfig {
    WindowDoubleClickConfig {
        interval_secs: 0.35,
        slop_logical: 10.0,
    }
}

/// The X server's XSETTINGS, which every X11 desktop serves, then KDE's own
/// file, which also serves a KDE session on Wayland.
#[cfg(target_os = "linux")]
fn native_double_click(conventions: &PointerConventions, _: f64) -> WindowDoubleClickConfig {
    #[cfg(feature = "x11")]
    let served = conventions
        .xsettings
        .as_ref()
        .and_then(linux::x11::XSettings::double_click);
    #[cfg(not(feature = "x11"))]
    let served = {
        let _ = conventions;
        None
    };
    served.or_else(linux::kde_double_click).unwrap_or_default()
}

/// Android and the web keep their settings where this crate does not
/// reach, so the common default stands.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "ios", target_os = "linux")))]
fn native_double_click(_: &PointerConventions, _: f64) -> WindowDoubleClickConfig {
    WindowDoubleClickConfig::default()
}
