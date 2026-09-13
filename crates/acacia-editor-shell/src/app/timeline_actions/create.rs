use slint::ComponentHandle;

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::{asset_id_for_path, reveal_created_asset, run_command};
use super::super::ActionContext;
use acacia_editor::project_paths::unique_asset_stem;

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
            let assets = context.session().borrow().snapshot().assets;
            let name = unique_asset_stem(&assets, "timelines", "Timeline");
            run_command(&context, &window, move |session| {
                let (result, path) = session.create_timeline(&name, 5.0);
                let asset_id = path
                    .map(|path| asset_id_for_path(session, &path))
                    .unwrap_or_default();
                reveal_created_asset(session, result, "timelines", &asset_id)
            });
        }
    });
}
