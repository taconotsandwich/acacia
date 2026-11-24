//! How dense the monitor under a window is.
//!
//! The scale factor a platform reports is its own convention for how many
//! pixels make a layout pixel, not a measurement: two monitors at scale 2 can
//! differ by half in how large the same pixel count looks. The density is the
//! measurement: physical pixels per inch, read from what the monitor reports
//! about its own size. A platform that does not say, or a monitor that reports
//! no size, has no density.

use winit::window::Window;

const MILLIMETRES_PER_INCH: f64 = 25.4;

/// The physical pixels per inch of the monitor `window` is on, when its
/// platform can say.
pub(super) fn window_pixels_per_inch(window: &Window) -> Option<f32> {
    native_pixels_per_inch(&window.current_monitor()?)
}

/// Pixels per inch across a span of `pixels` that is `millimetres` wide. A
/// span with no size, as a projector or a virtual display reports, has none.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn pixels_per_inch(pixels: u32, millimetres: f64) -> Option<f32> {
    (pixels > 0 && millimetres.is_finite() && millimetres > 0.0)
        .then(|| (f64::from(pixels) * MILLIMETRES_PER_INCH / millimetres) as f32)
}

/// macOS states a display's size in millimetres; the monitor's size is in the
/// backing pixels a window on it draws.
#[cfg(target_os = "macos")]
fn native_pixels_per_inch(monitor: &winit::monitor::MonitorHandle) -> Option<f32> {
    use winit::platform::macos::MonitorHandleExtMacOS;
    let millimetres = objc2_core_graphics::CGDisplayScreenSize(monitor.native_id());
    pixels_per_inch(monitor.size().width, millimetres.width)
}

/// Windows reports the panel's own density directly; its window pixels are
/// the panel's pixels.
#[cfg(target_os = "windows")]
fn native_pixels_per_inch(monitor: &winit::monitor::MonitorHandle) -> Option<f32> {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_RAW_DPI};
    use winit::platform::windows::MonitorHandleExtWindows;
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: the handle is a live monitor winit enumerated, and both outputs
    // are writable locals.
    let status = unsafe {
        GetDpiForMonitor(
            monitor.hmonitor() as windows_sys::Win32::Graphics::Gdi::HMONITOR,
            MDT_RAW_DPI,
            &mut x,
            &mut y,
        )
    };
    (status == 0 && x > 0).then_some(x as f32)
}

/// winit does not carry the size X11, Wayland, the web or the mobile
/// platforms report for a monitor, so those report no density.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn native_pixels_per_inch(_: &winit::monitor::MonitorHandle) -> Option<f32> {
    None
}
