use slint::ComponentHandle;

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;
use acacia_editor::session::AssetCreation;

pub(super) fn wire_timeline_create_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    bridge.on_create_timeline({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if !window.global::<EditorBridge>().get_can_create_timeline() {
                tracing::warn!("Timeline creation is unavailable: acacia-timeline is not enabled");
                return;
            }
            run_command(&context, &window, |session| {
                session.create_and_select_asset(AssetCreation::Timeline)
            });
        }
    });
}
