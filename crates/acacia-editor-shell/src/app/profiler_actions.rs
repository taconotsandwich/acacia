use super::action_surface::ActionSurface;
use super::ActionContext;

pub(super) fn wire_profiler_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let profiler = surface.global::<crate::ProfilerContract>();

    // Pin the detail view to the clicked frame and stop following live.
    profiler.on_select_frame({
        let context = context.clone();
        move |frame| {
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .profiler
                .select_frame(frame.max(0) as u64);
        }
    });

    profiler.on_toggle_follow_live({
        let context = context.clone();
        move |on| {
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .profiler
                .follow_live = on;
        }
    });

    profiler.on_toggle_profiling({
        let context = context.clone();
        move |on| {
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .profiler
                .enabled = on;
            context.render().set_profiling_enabled(on);
        }
    });

    // Export the captured frames as a Chrome/Perfetto trace via a native save
    // dialog, mirroring the asset Move flow.
    profiler.on_export_trace({
        let context = context.clone();
        move || {
            let Some(picked) = rfd::FileDialog::new()
                .set_file_name("profile.json")
                .save_file()
            else {
                return;
            };
            if let Err(err) = context.render().export_trace(&picked) {
                eprintln!(
                    "acacia-editor-shell: failed to write trace to {}: {err}",
                    picked.display()
                );
            }
        }
    });
}
