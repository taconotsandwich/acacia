use slint::ComponentHandle;

use crate::MainWindow;

use super::super::ActionContext;

pub(super) fn wire_platform_build_actions(window: &MainWindow, context: &ActionContext) {
    window.global::<crate::EditorActions>().on_start_build({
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
