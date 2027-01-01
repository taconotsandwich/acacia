//! Per-window keep-screen-awake request tracking and platform wake assertions.
//!
//! Keeping the screen awake is a per-window request: the platform assertion is
//! held while at least one open window has requested it, and released when the
//! last such window clears its request, closes, or the application exits. On
//! platforms without support (or when the OS refuses), the first failed request
//! logs one warning and the window's applied state stays `false`. Windows and
//! macOS hold a power assertion, iOS turns the idle timer off, and Android
//! sets `FLAG_KEEP_SCREEN_ON` on the activity's window.

use std::collections::BTreeSet;

use acacia_core::WindowId as AcaciaWindowId;

pub(super) trait ScreenAwakeBackend {
    /// Acquire the platform display-wake assertion (active windows 0 -> 1).
    fn acquire(&mut self) -> Result<(), String>;

    /// Release the platform display-wake assertion (active windows 1 -> 0).
    fn release(&mut self);
}

pub(super) struct ScreenAwakeTracker {
    backend: Box<dyn ScreenAwakeBackend>,
    requested_windows: BTreeSet<AcaciaWindowId>,
    active_windows: BTreeSet<AcaciaWindowId>,
    warned_failure: bool,
}

impl Default for ScreenAwakeTracker {
    fn default() -> Self {
        Self::with_backend(PlatformScreenAwake::new())
    }
}

impl ScreenAwakeTracker {
    pub(super) fn with_backend(backend: impl ScreenAwakeBackend + 'static) -> Self {
        Self {
            backend: Box::new(backend),
            requested_windows: BTreeSet::new(),
            active_windows: BTreeSet::new(),
            warned_failure: false,
        }
    }

    fn activate(&mut self, id: AcaciaWindowId) -> bool {
        if self.active_windows.contains(&id) {
            return true;
        }
        if self.active_windows.is_empty()
            && let Err(reason) = self.backend.acquire()
        {
            if !self.warned_failure {
                self.warned_failure = true;
                tracing::warn!(
                    window = id.value(),
                    %reason,
                    "keep screen awake request could not be applied on this platform"
                );
            }
            return false;
        }
        self.active_windows.insert(id);
        true
    }

    fn deactivate(&mut self, id: AcaciaWindowId) {
        if self.active_windows.remove(&id) && self.active_windows.is_empty() {
            self.backend.release();
        }
    }

    /// Record a keep-screen-awake request for `id`, applying it immediately
    /// when `window_exists` is `true` or retaining it until
    /// [`Self::on_window_created`] when the native window does not exist yet.
    /// Returns the actually applied state for that window.
    pub(super) fn request(&mut self, id: AcaciaWindowId, keep_awake: bool, window_exists: bool) -> bool {
        if keep_awake {
            self.requested_windows.insert(id);
            if window_exists { self.activate(id) } else { false }
        } else {
            self.requested_windows.remove(&id);
            self.deactivate(id);
            false
        }
    }

    /// Apply any standing keep-screen-awake request once `id`'s native window
    /// exists, returning the actually applied state.
    pub(super) fn on_window_created(&mut self, id: AcaciaWindowId) -> bool {
        if self.requested_windows.contains(&id) {
            self.activate(id)
        } else {
            false
        }
    }

    /// Apply a keep-screen-awake request for an existing window `id`.
    #[cfg(test)]
    pub(super) fn set(&mut self, id: AcaciaWindowId, keep_awake: bool) -> bool {
        self.request(id, keep_awake, true)
    }

    /// Release any standing or active keep-screen-awake request for a closing
    /// window.
    pub(super) fn release_window(&mut self, id: AcaciaWindowId) {
        self.requested_windows.remove(&id);
        self.deactivate(id);
    }

    /// Release all keep-screen-awake requests when the application exits.
    pub(super) fn release_all(&mut self) {
        self.requested_windows.clear();
        if !self.active_windows.is_empty() {
            self.active_windows.clear();
            self.backend.release();
        }
    }

    #[cfg(test)]
    pub(super) fn is_active(&self, id: AcaciaWindowId) -> bool {
        self.active_windows.contains(&id)
    }
}

impl Drop for ScreenAwakeTracker {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    use super::ScreenAwakeBackend;

    pub(in crate::event_loop) struct PlatformScreenAwake {
        held: bool,
    }

    impl PlatformScreenAwake {
        pub(super) fn new() -> Self {
            Self { held: false }
        }
    }

    impl ScreenAwakeBackend for PlatformScreenAwake {
        fn acquire(&mut self) -> Result<(), String> {
            if self.held {
                return Ok(());
            }
            // SAFETY: `SetThreadExecutionState` takes a bitmask of Win32 power
            // flags for the calling thread and returns the previous state (0 on
            // failure).
            let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
            if previous == 0 {
                return Err("SetThreadExecutionState returned 0".to_owned());
            }
            self.held = true;
            Ok(())
        }

        fn release(&mut self) {
            if self.held {
                self.held = false;
                // SAFETY: `ES_CONTINUOUS` alone clears the display/system wake
                // requirement previously set on this thread.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_core_foundation::CFString;

    use super::ScreenAwakeBackend;

    type IOPMAssertionLevel = u32;
    type IOPMAssertionID = u32;
    type IOReturn = i32;

    const K_IOPM_ASSERTION_LEVEL_ON: IOPMAssertionLevel = 255;
    const K_IO_RETURN_SUCCESS: IOReturn = 0;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: &CFString,
            assertion_level: IOPMAssertionLevel,
            assertion_name: &CFString,
            assertion_id: *mut IOPMAssertionID,
        ) -> IOReturn;
        fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> IOReturn;
    }

    pub(in crate::event_loop) struct PlatformScreenAwake {
        assertion_id: Option<IOPMAssertionID>,
    }

    impl PlatformScreenAwake {
        pub(super) fn new() -> Self {
            Self { assertion_id: None }
        }
    }

    impl ScreenAwakeBackend for PlatformScreenAwake {
        fn acquire(&mut self) -> Result<(), String> {
            if self.assertion_id.is_some() {
                return Ok(());
            }
            let assertion_type = CFString::from_str("PreventUserIdleDisplaySleep");
            let assertion_name = CFString::from_str("Acacia Window KeepScreenAwake");
            let mut id: IOPMAssertionID = 0;
            // SAFETY: Both `CFString` references stay live for the call and
            // `id` is a valid, aligned out-pointer.
            let status = unsafe {
                IOPMAssertionCreateWithName(&assertion_type, K_IOPM_ASSERTION_LEVEL_ON, &assertion_name, &mut id)
            };
            if status != K_IO_RETURN_SUCCESS {
                return Err(format!("IOPMAssertionCreateWithName failed with IOReturn {status}"));
            }
            self.assertion_id = Some(id);
            Ok(())
        }

        fn release(&mut self) {
            if let Some(id) = self.assertion_id.take() {
                // SAFETY: `id` came from a successful
                // `IOPMAssertionCreateWithName` and `take()` ensures single
                // release.
                let _ = unsafe { IOPMAssertionRelease(id) };
            }
        }
    }
}

#[cfg(target_os = "ios")]
mod platform {
    use objc2::MainThreadMarker;
    use objc2_ui_kit::UIApplication;

    use super::ScreenAwakeBackend;

    pub(in crate::event_loop) struct PlatformScreenAwake;

    impl PlatformScreenAwake {
        pub(super) fn new() -> Self {
            Self
        }

        fn set_idle_timer_disabled(disabled: bool) -> Result<(), String> {
            let mtm = MainThreadMarker::new().ok_or("the idle timer is set on the main thread")?;
            UIApplication::sharedApplication(mtm).setIdleTimerDisabled(disabled);
            Ok(())
        }
    }

    impl ScreenAwakeBackend for PlatformScreenAwake {
        fn acquire(&mut self) -> Result<(), String> {
            Self::set_idle_timer_disabled(true)
        }

        fn release(&mut self) {
            let _ = Self::set_idle_timer_disabled(false);
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use winit::platform::android::activity::{AndroidApp, WindowManagerFlags};

    use super::ScreenAwakeBackend;

    /// Keeps the screen on through the activity's window. Android applies
    /// the flag on the activity's own thread and drops it with the window.
    pub(in crate::event_loop) struct ActivityScreenAwake {
        app: AndroidApp,
    }

    impl ActivityScreenAwake {
        pub(in crate::event_loop) fn new(app: AndroidApp) -> Self {
            Self { app }
        }
    }

    impl ScreenAwakeBackend for ActivityScreenAwake {
        fn acquire(&mut self) -> Result<(), String> {
            self.app
                .set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
            Ok(())
        }

        fn release(&mut self) {
            self.app
                .set_window_flags(WindowManagerFlags::empty(), WindowManagerFlags::KEEP_SCREEN_ON);
        }
    }
}

#[cfg(target_os = "android")]
pub(super) use android::ActivityScreenAwake;

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios")))]
mod platform {
    use super::ScreenAwakeBackend;

    pub(in crate::event_loop) struct PlatformScreenAwake;

    impl PlatformScreenAwake {
        pub(super) fn new() -> Self {
            Self
        }
    }

    impl ScreenAwakeBackend for PlatformScreenAwake {
        fn acquire(&mut self) -> Result<(), String> {
            Err("keep screen awake is not supported on this platform".to_owned())
        }

        fn release(&mut self) {}
    }
}

pub(super) use platform::PlatformScreenAwake;

#[cfg(test)]
#[path = "../tests/event_loop/screen_awake.rs"]
mod tests;
