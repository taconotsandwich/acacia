use super::action_surface::ActionSurface;
use super::ActionContext;
use slint::ComponentHandle;

pub(super) fn wire_profiler_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let profiler = surface.global::<crate::ProfilerContract>();

    // Pin the detail view to the clicked frame and stop following live.
    profiler.on_select_frame({
        let context = context.clone();
        move |frame| {
            if let Ok(frame) = frame.parse::<u64>() {
                context.services().select_profiler_frame(frame);
            }
        }
    });

    profiler.on_toggle_follow_live({
        let context = context.clone();
        move |on| {
            context.services().follow_live_profiler(on);
        }
    });

    profiler.on_toggle_profiling({
        let context = context.clone();
        move |on| {
            context.services().set_profiling_enabled(on);
        }
    });

    // Export the captured frames as a Chrome/Perfetto trace via a native save
    // dialog, mirroring the asset Move flow.
    profiler.on_export_trace({
        let context = context.clone();
        let weak = surface.main_window().as_weak();
        move || {
            let trace = context.services().prepare_trace_export();
            let Some(picked) = rfd::FileDialog::new()
                .set_file_name("profile.json")
                .save_file()
            else {
                return;
            };
            context.services().export_trace(trace, &picked);
            if let Some(window) = weak.upgrade() {
                super::console::sync_console(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                );
            }
        }
    });
}
