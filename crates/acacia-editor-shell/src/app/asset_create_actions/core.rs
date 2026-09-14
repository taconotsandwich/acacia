use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;
use crate::EditorBridge;
use acacia_editor::session::{AssetCreation, EditorSession};
use slint::ComponentHandle;

pub(super) fn wire_core_asset_create_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    actions.on_create_folder({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                run_command(
                    &context,
                    &window,
                    EditorSession::create_and_select_asset_folder,
                );
            }
        }
    });
    actions.on_create_data_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |type_name| {
            if let Some(window) = weak.upgrade() {
                run_command(&context, &window, |session| {
                    session.create_and_select_asset(AssetCreation::Data(type_name.as_str()))
                });
            }
        }
    });
    actions.on_create_script({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let result = run_command(&context, &window, |session| {
                    session.create_and_select_asset(AssetCreation::Script)
                });
                if result.is_success() {
                    let snapshot = context.session().borrow().snapshot();
                    if let Some(asset) = snapshot
                        .assets
                        .iter()
                        .find(|asset| asset.id == snapshot.selected_asset_id)
                    {
                        window
                            .global::<EditorBridge>()
                            .set_pending_asset_rename_path(asset.path.as_str().into());
                    }
                }
            }
        }
    });
}
