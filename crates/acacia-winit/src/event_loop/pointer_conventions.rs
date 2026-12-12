//! The platform's pointer conventions: its double-click limits, and when the
//! secondary button opens a context menu.
//!
//! How far apart two clicks may come, and how far the pointer may drift
//! between them, are user settings on macOS and Windows, read from the
//! platform each frame so a change applies at once. Elsewhere the platform's
//! own default stands.

use acacia_window::WindowDoubleClickConfig;

/// Windows opens a context menu as the secondary button comes up; macOS,
/// Linux desktops and touch platforms open it as the button goes down.
pub(super) const CONTEXT_MENU_ON_PRESS: bool = !cfg!(target_os = "windows");

/// The double-click limits the platform sets, for a window drawn at
/// `scale_factor`.
pub(super) fn platform_double_click(scale_factor: f64) -> WindowDoubleClickConfig {
    native_double_click(scale_factor)
}

/// AppKit states the interval; its drift limit is not a setting.
#[cfg(target_os = "macos")]
fn native_double_click(_: f64) -> WindowDoubleClickConfig {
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
fn native_double_click(scale_factor: f64) -> WindowDoubleClickConfig {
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
fn native_double_click(_: f64) -> WindowDoubleClickConfig {
    WindowDoubleClickConfig {
        interval_secs: 0.35,
        slop_logical: 10.0,
    }
}

/// X11, Wayland, Android and the web keep their settings where winit does
/// not reach, so the common default stands.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "ios")))]
fn native_double_click(_: f64) -> WindowDoubleClickConfig {
    WindowDoubleClickConfig::default()
}
