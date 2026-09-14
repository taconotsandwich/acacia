use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::dock_actions::with_dock_save;
use super::super::ActionContext;
use acacia_editor::panels;
use slint::ComponentHandle;

pub(super) fn wire_build_window_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    let build = surface.global::<crate::BuildContract>();
    actions.on_open_build_window({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .build
                .error
                .clear();
            super::super::apply_refresh(
                &window,
                &context,
                &[acacia_editor::session::EditorRefreshHint::Project],
            );
            with_dock_save(context.dock(), &window, |state| {
                state.open_or_select_panel(panels::BUILD);
            });
        }
    });
    build.on_set_build_target({
        let context = context.clone();
        let weak = window.as_weak();
        move |token| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.set_build_target(token.as_str())
            });
        }
    });
    build.on_set_build_release({
        let context = context.clone();
        let weak = window.as_weak();
        move |release| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.set_build_release(release)
            });
        }
    });
}
