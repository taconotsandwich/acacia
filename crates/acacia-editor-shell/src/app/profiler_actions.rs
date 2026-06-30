use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;

use super::ProfilerUiState;

pub(super) fn wire_profiler_actions(
    window: &MainWindow,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();

    // Pin the detail view to the clicked frame and stop following live.
    bridge.on_select_frame({
        let profiler_ui = Rc::clone(profiler_ui);
        move |frame| {
            let mut ui = profiler_ui.borrow_mut();
            ui.selected = Some(frame.max(0) as u64);
            ui.follow_live = false;
        }
    });

    bridge.on_toggle_follow_live({
        let profiler_ui = Rc::clone(profiler_ui);
        move |on| {
            profiler_ui.borrow_mut().follow_live = on;
        }
    });

    bridge.on_toggle_profiling({
        let profiler_ui = Rc::clone(profiler_ui);
        let renderer = Rc::clone(renderer);
        move |on| {
            profiler_ui.borrow_mut().enabled = on;
            renderer.borrow_mut().set_profiling_enabled(on);
        }
    });

    // Export the captured frames as a Chrome/Perfetto trace via a native save
    // dialog, mirroring the asset Move flow.
    bridge.on_export_trace({
        let renderer = Rc::clone(renderer);
        move || {
            let Some(picked) = rfd::FileDialog::new()
                .set_file_name("profile.json")
                .save_file()
            else {
                return;
            };
            let trace = renderer.borrow().export_trace();
            if let Err(err) = std::fs::write(&picked, trace) {
                eprintln!(
                    "acacia-editor-shell: failed to write trace to {}: {err}",
                    picked.display()
                );
            }
        }
    });
}
