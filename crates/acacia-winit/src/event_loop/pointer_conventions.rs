//! The platform's pointer conventions: its double-click limits.
//!
//! How far apart two clicks may come, and how far the pointer may drift
//! between them, are user settings. They change only in another app, so
//! they are read when the app starts or resumes and whenever one of its
//! windows gains focus: macOS and Windows state them, an X11 desktop serves
//! them as XSETTINGS, KDE keeps them in its own file, and Android's
//! `ViewConfiguration` answers them. On Wayland, GNOME's settings portal
//! reports the interval once and then each change as it happens. Where
//! none is set the common default stands.
//!
//! The web always keeps the common default: a browser exposes neither the
//! user's interval nor a click count on pointer events, whose `detail` the
//! Pointer Events specification leaves at 0, so no page can learn the
//! limits.

use acacia_window::WindowDoubleClickConfig;
use winit::event_loop::ActiveEventLoop;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "linux")]
pub(super) mod linux;

/// The double-click limits as the platform states them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct DoubleClickSetting {
    /// The longest gap between two clicks, in seconds.
    pub(super) interval_secs: f64,
    /// How far the pointer may drift between them, in pixels.
    pub(super) slop: f64,
    /// Whether `slop` counts physical pixels, of which a window drawn at a
    /// larger scale counts fewer logical ones, rather than logical pixels.
    pub(super) physical: bool,
}

impl Default for DoubleClickSetting {
    /// The common default.
    fn default() -> Self {
        Self::logical(WindowDoubleClickConfig::default())
    }
}

impl DoubleClickSetting {
    /// Limits stated in logical pixels.
    pub(super) fn logical(config: WindowDoubleClickConfig) -> Self {
        Self {
            interval_secs: config.interval_secs,
            slop: f64::from(config.slop_logical),
            physical: false,
        }
    }

    /// The limits for a window drawn at `scale_factor`.
    pub(super) fn at(self, scale_factor: f64) -> WindowDoubleClickConfig {
        let slop = if self.physical {
            self.slop / scale_factor.max(0.0001)
        } else {
            self.slop
        };
        WindowDoubleClickConfig {
            interval_secs: self.interval_secs,
            slop_logical: slop as f32,
        }
    }
}

/// Where the platform keeps its double-click limits, and the limits it
/// last stated.
#[derive(Default)]
pub(super) struct PointerConventions {
    setting: DoubleClickSetting,
    /// The XSETTINGS of the X server the event loop connects to.
    #[cfg(all(target_os = "linux", feature = "x11"))]
    xsettings: Option<linux::x11::XSettings>,
    /// The interval, in seconds, the settings portal last reported.
    #[cfg(target_os = "linux")]
    portal_interval: Option<f64>,
}

impl PointerConventions {
    /// The conventions of the display `event_loop` connects to. On Wayland
    /// the settings portal hands each interval it reports to the event loop
    /// through `proxy`.
    #[cfg(target_os = "linux")]
    pub(super) fn watch(
        event_loop: &impl winit::raw_window_handle::HasDisplayHandle,
        proxy: &winit::event_loop::EventLoopProxy<super::AcaciaEvent>,
    ) -> Self {
        use winit::raw_window_handle::RawDisplayHandle;
        let display = event_loop.display_handle().map(|handle| handle.as_raw());
        if matches!(display, Ok(RawDisplayHandle::Wayland(_))) {
            linux::portal::watch(proxy.clone());
        }
        Self {
            #[cfg(feature = "x11")]
            xsettings: match display {
                Ok(RawDisplayHandle::Xlib(display)) => display.display.and_then(|pointer| {
                    // SAFETY: the display is the event loop's, and the app
                    // reads it only on the event loop's thread while the
                    // loop runs.
                    unsafe { linux::x11::XSettings::new(pointer, display.screen) }
                }),
                _ => None,
            },
            ..Self::default()
        }
    }

    /// Takes the interval the settings portal reported.
    #[cfg(target_os = "linux")]
    pub(super) fn set_portal_interval(&mut self, interval_secs: Option<f64>) {
        self.portal_interval = interval_secs;
    }

    /// Reads the platform's limits again: the app started or resumed, or
    /// one of its windows gained focus.
    pub(super) fn refresh(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_os = "android"))]
        let _ = event_loop;
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
        let setting = native_double_click();
        #[cfg(target_os = "linux")]
        let setting = self.linux_double_click().unwrap_or_default();
        #[cfg(target_os = "android")]
        let setting = {
            use winit::platform::android::ActiveEventLoopExtAndroid;
            android::double_click(event_loop.android_app()).unwrap_or_default()
        };
        #[cfg(not(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "ios",
            target_os = "linux",
            target_os = "android"
        )))]
        let setting = DoubleClickSetting::default();
        self.setting = setting;
    }

    /// The limits for a window drawn at `scale_factor`.
    pub(super) fn double_click(&self, scale_factor: f64) -> WindowDoubleClickConfig {
        self.setting.at(scale_factor)
    }

    /// The X server's XSETTINGS, which every X11 desktop serves, then KDE's
    /// own file, which also serves a KDE session on Wayland, then the
    /// interval the settings portal reported.
    #[cfg(target_os = "linux")]
    fn linux_double_click(&self) -> Option<DoubleClickSetting> {
        #[cfg(feature = "x11")]
        let served = self.xsettings.as_ref().and_then(linux::x11::XSettings::double_click);
        #[cfg(not(feature = "x11"))]
        let served = None;
        served
            .or_else(linux::kde_double_click)
            .map(DoubleClickSetting::logical)
            .or_else(|| {
                self.portal_interval.map(|interval_secs| DoubleClickSetting {
                    interval_secs,
                    ..DoubleClickSetting::default()
                })
            })
    }
}

/// AppKit states the interval; its drift limit is not a setting.
#[cfg(target_os = "macos")]
pub(super) fn native_double_click() -> DoubleClickSetting {
    use objc2::runtime::AnyClass;
    use objc2::{class, msg_send};
    let event: &AnyClass = class!(NSEvent);
    // SAFETY: `+[NSEvent doubleClickInterval]` is a class property that
    // takes no arguments and answers an `NSTimeInterval`, a double.
    let interval: f64 = unsafe { msg_send![event, doubleClickInterval] };
    DoubleClickSetting {
        interval_secs: interval,
        ..DoubleClickSetting::default()
    }
}

/// Windows states the interval in milliseconds and the drift limit as the
/// physical rectangle centred on the first click.
#[cfg(target_os = "windows")]
pub(super) fn native_double_click() -> DoubleClickSetting {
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
    DoubleClickSetting {
        interval_secs: f64::from(millis) / 1000.0,
        slop: f64::from(width.max(height)) * 0.5,
        physical: true,
    }
}

/// Android's double-tap timeout, in milliseconds, and its scaled double-tap
/// slop, in physical pixels. A value that is no positive number keeps the
/// common one.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_double_click(timeout_millis: i32, slop_pixels: i32) -> DoubleClickSetting {
    let default = DoubleClickSetting::default();
    let interval_secs = if timeout_millis > 0 {
        f64::from(timeout_millis) / 1000.0
    } else {
        default.interval_secs
    };
    if slop_pixels < 0 {
        return DoubleClickSetting {
            interval_secs,
            ..default
        };
    }
    DoubleClickSetting {
        interval_secs,
        slop: f64::from(slop_pixels),
        physical: true,
    }
}

/// UIKit chains taps within a third of a second and ten points.
#[cfg(target_os = "ios")]
pub(super) fn native_double_click() -> DoubleClickSetting {
    DoubleClickSetting {
        interval_secs: 0.35,
        slop: 10.0,
        physical: false,
    }
}
