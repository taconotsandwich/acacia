use std::time::Duration;

use slint::ComponentHandle;

use crate::MainWindow;

pub(super) fn request_startup_maximize(window: &MainWindow) {
    window.window().set_maximized(true);
    maximize_native_window_to_visible_frame(window);
    let weak_window = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(100), move || {
        if let Some(window) = weak_window.upgrade() {
            window.window().set_maximized(true);
            maximize_native_window_to_visible_frame(&window);
        }
    });
}

#[cfg(target_os = "macos")]
fn maximize_native_window_to_visible_frame(window: &MainWindow) {
    let Some(main_thread) = objc2::MainThreadMarker::new() else {
        return;
    };
    let Some(screen) = objc2_app_kit::NSScreen::mainScreen(main_thread) else {
        return;
    };
    let screen_frame = screen.frame();
    let visible_frame = screen.visibleFrame();
    let top = screen_frame.size.height - (visible_frame.origin.y + visible_frame.size.height);
    let left = visible_frame.origin.x.round().max(0.0) as f32;
    let top = top.round().max(0.0) as f32;
    let width = visible_frame.size.width.round().max(1100.0) as f32;
    let height = visible_frame.size.height.round().max(720.0) as f32;

    window
        .window()
        .set_position(slint::LogicalPosition::new(left, top));
    window
        .window()
        .set_size(slint::LogicalSize::new(width, height));
}

#[cfg(not(target_os = "macos"))]
fn maximize_native_window_to_visible_frame(_window: &MainWindow) {}

/// Surface the world's unsaved-changes state through the native macOS
/// document-edited indicator (the dot inside the window's close button). The
/// Save button used to be the only "unsaved changes" cue in the chrome; with the
/// toolbar collapsed to a transport cluster, this routes the same signal to the
/// OS. Keyed to `snapshot.is_world_dirty` (the genuine "has unsaved edits" flag);
/// `can_save_world` only reports that *a* document is open, so it would pin the
/// dot on for the whole session. Called from every snapshot sync so the dot
/// tracks the state at each transition. No-op until the window has a native
/// handle (after `show()`), and `setDocumentEdited:` is idempotent so re-applying
/// the same value every sync is harmless. Main window only — floating panels are
/// not documents.
#[cfg(target_os = "macos")]
pub(super) fn set_main_window_document_edited(window: &MainWindow, edited: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // Bind the Slint `WindowHandle` so the borrowed `raw_window_handle::WindowHandle`
    // (and the `RawWindowHandle` read out of it) does not outlive a temporary.
    let provider = window.window().window_handle();
    let Ok(handle) = provider.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // The AppKit handle points at the content NSView; its `window` is the
    // NSWindow we tag. SAFETY: the pointer is a live NSView owned by the Slint
    // winit backend for the duration of this call (we are on the UI thread, mid
    // event-loop), so retaining it and reading `window` is sound.
    let ns_view: &objc2_app_kit::NSView =
        unsafe { appkit.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    if let Some(ns_window) = ns_view.window() {
        ns_window.setDocumentEdited(edited);
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn set_main_window_document_edited(_window: &MainWindow, _edited: bool) {}
