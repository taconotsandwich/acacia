use super::action_context::ActionContext;
use super::viewport_context::sync_viewport_context_from_dock;
use crate::MainWindow;
use acacia_editor_protocol::EditorHostResponse;

pub(super) fn live_dock_select_panel(
    window: &MainWindow,
    actions: &ActionContext,
    panel: &str,
) -> EditorHostResponse {
    let response = {
        let mut dock = actions.dock().borrow_mut();
        let response = acacia_editor_host::live_routes::select_dock_panel(&mut dock, panel);
        crate::dock::bind::push_models(&mut dock, window);
        response
    };
    if response.is_success() {
        sync_viewport_context_from_dock(
            window,
            actions.dock(),
            actions.session(),
            actions.render(),
            actions.ui().floating_windows(),
        );
    }
    response
}
