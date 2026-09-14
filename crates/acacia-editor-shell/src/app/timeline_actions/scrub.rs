use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::viewport_reflect::end_timeline_scrub;
use super::super::ActionContext;

pub(super) fn wire_timeline_scrub_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let timeline = surface.global::<crate::TimelineContract>();

    timeline.on_timeline_scrub({
        let context = context.clone();
        let weak = window.as_weak();
        move |time| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let selection = context.session().borrow_mut().scrub_timeline(time);
            context
                .render()
                .preview_timeline_at(&context.session().borrow(), selection.playhead);
            super::present_selection(&window, &context, &selection);
        }
    });

    timeline.on_timeline_scrub_end({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            end_timeline_scrub(
                &window,
                context.session(),
                context.render(),
                context.ui().floating_windows(),
            );
        }
    });
}
