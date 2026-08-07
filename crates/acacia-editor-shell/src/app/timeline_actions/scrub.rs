use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::viewport_reflect::{end_timeline_scrub, preview_timeline_at};
use super::super::ActionContext;

pub(super) fn wire_timeline_scrub_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let timeline = surface.global::<crate::TimelineContract>();

    timeline.on_timeline_scrub({
        let context = context.clone();
        let weak = window.as_weak();
        move |time| {
            if weak.upgrade().is_none() {
                return;
            }
            preview_timeline_at(context.session(), context.render(), time);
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
