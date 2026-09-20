use super::action_context::ActionContext;
use super::apply_refresh;
use super::play_session::sync_play_session_state;
use super::viewport_surfaces::surface_metrics;
use crate::MainWindow;
use acacia_editor::{host::EditorHost, panels};
use acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics;

pub(super) struct LiveDispatcher {
    host: EditorHost,
    actions: ActionContext,
}

impl LiveDispatcher {
    pub(super) fn new(host: EditorHost, actions: ActionContext) -> Self {
        Self { host, actions }
    }
}

pub(super) fn control_dispatch_on_ui(
    window: &MainWindow,
    dispatcher: &LiveDispatcher,
    line: &str,
) -> String {
    let actions = &dispatcher.actions;
    let floating = actions.ui().floating_windows();
    let outcome = acacia_editor_host::live_routes::dispatch_line(
        &dispatcher.host,
        actions.services(),
        EditorSurfaceMetrics {
            world: surface_metrics(window, floating, panels::VIEWPORT),
            asset_preview: surface_metrics(window, floating, panels::ASSET_PREVIEW),
            game_view: surface_metrics(window, floating, panels::GAME_VIEW),
        },
        line,
    );
    sync_play_session_state(
        window,
        floating,
        actions.session().borrow().play_session_state(),
    );
    super::surface_sync::set_is_building_surfaces(
        window,
        floating,
        actions.background().is_building(),
    );
    crate::dock::bind::push_models(&mut actions.dock().borrow_mut(), window);
    if outcome.dock_changed {
        super::viewport_context::sync_viewport_context_from_dock(
            window,
            actions.dock(),
            actions.session(),
            actions.render(),
            floating,
        );
    }
    apply_refresh(window, actions, &outcome.line.hints);
    outcome.line.json
}
