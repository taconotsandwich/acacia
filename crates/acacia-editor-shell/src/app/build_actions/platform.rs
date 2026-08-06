use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::ActionContext;

pub(super) fn wire_platform_build_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    surface.global::<crate::EditorActions>().on_start_build({
        let context = context.clone();
        let weak = window.as_weak();
        move |run| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.background().start_platform_build(
                &window,
                context.session(),
                context.ui(),
                context.project_root().as_path(),
                run,
            );
        }
    });
}
