use super::action_surface::ActionSurface;
use super::ActionContext;

mod create;
mod edit;
mod scrub;

pub(super) fn wire_timeline_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    create::wire_timeline_create_actions(surface, actions);
    edit::wire_timeline_edit_actions(surface, actions);
    scrub::wire_timeline_scrub_actions(surface, actions);
}

pub(super) fn present_selection(
    window: &crate::MainWindow,
    actions: &ActionContext,
    selection: &acacia_editor::presentation::timeline::TimelineSelection,
) {
    use slint::ComponentHandle;
    crate::dock::sinks::sync_timeline_selection(
        &window.global::<crate::TimelineContract>(),
        selection,
    );
    actions.ui().floating_windows().for_each(|floating| {
        crate::dock::sinks::sync_timeline_selection(
            &floating.global::<crate::TimelineContract>(),
            selection,
        );
    });
}
