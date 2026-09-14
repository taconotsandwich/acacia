use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;
use super::present_selection;
use acacia_ui_controls::TimeSpanDrag;
use slint::ComponentHandle;

pub(super) fn wire_timeline_edit_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let timeline = surface.global::<crate::TimelineContract>();
    timeline.on_timeline_add_track({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.timeline_add_default_track()
            });
        }
    });
    timeline.on_timeline_add_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.timeline_append_clip());
        }
    });
    timeline.on_timeline_remove_clip({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.timeline_remove_selected_clip()
            });
        }
    });
    timeline.on_timeline_drag_began({
        let context = context.clone();
        let weak = window.as_weak();
        move |track, clip, mode, anchor, scale| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let mode = match mode {
                0 => TimeSpanDrag::Move,
                1 => TimeSpanDrag::TrimStart,
                2 => TimeSpanDrag::TrimEnd,
                _ => return,
            };
            let selection = context.session().borrow_mut().begin_timeline_drag(
                track.as_str(),
                clip.as_str(),
                mode,
                anchor,
                scale,
            );
            present_selection(&window, &context, &selection);
        }
    });
    timeline.on_timeline_drag_moved({
        let context = context.clone();
        let weak = window.as_weak();
        move |pointer| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let selection = context.session().borrow_mut().update_timeline_drag(pointer);
            present_selection(&window, &context, &selection);
        }
    });
    timeline.on_timeline_drag_cancelled({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let selection = context.session().borrow_mut().cancel_timeline_drag();
            present_selection(&window, &context, &selection);
        }
    });
    timeline.on_timeline_drag_finished({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.commit_timeline_drag());
        }
    });
}
