use super::ActionContext;
use crate::{EditorBridge, FloatingPanelWindow, ViewportContract};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Initialize a new native window from shared editor data. Window-local focus,
/// popovers, and pointer capture start fresh in its own frontend components.
pub(super) fn initialize_floating_surface(floating: &FloatingPanelWindow, actions: &ActionContext) {
    let session = actions.session().borrow();
    let snapshot = session.snapshot();
    crate::dock::sinks::sync_all(floating, &snapshot, actions.ui().thumbnails());
    let bridge = floating.global::<EditorBridge>();
    let viewport = floating.global::<ViewportContract>();
    super::project_capabilities::sync_package_capabilities_for_project(
        &bridge,
        &viewport,
        actions.project_root().as_deref(),
    );
    super::play_session::apply_play_chrome_state(
        &bridge,
        acacia_editor::presentation::play::play_chrome_state(session.play_session_state()),
    );
    bridge.set_is_building(actions.background().is_building());
    viewport.set_active_tool(acacia_editor_host::viewport_input::active_tool_index(
        &snapshot.active_tool,
    ));
    let (mode, overlay) = actions.render().viewport_view_state();
    viewport.set_viewport_view_mode(mode.index());
    viewport.set_navigation_overlay_visible(overlay);
    bridge.set_recent_project_rows(super::recent_projects::recent_project_rows(&session));
    let declarations = actions.managed_editor().borrow();
    bridge.set_managed_menu_items(super::managed_declarations::managed_menu_entries(
        &declarations,
    ));
    if let Some(manifest) = session.component_manifest() {
        bridge.set_node_create_menu_entries(super::managed_declarations::node_create_menu_entries(
            &declarations,
            manifest,
        ));
    }
    drop(declarations);
    drop(session);
    let dock = actions.dock().borrow();
    project_window_menu(&bridge, &dock);
    if let Some(drag) = dock.panel_drag() {
        super::dock_actions::drag::project_drag(&bridge, drag, &dock.title_for(&drag.panel));
    }
    drop(dock);
    #[cfg(feature = "editor-package-acacia-graph")]
    {
        let mut session = actions.session().borrow_mut();
        let state = actions.graph_surface();
        let panel = state.project_session(&mut session);
        super::graph_surface::sync_graph_target(
            &bridge,
            &floating.global::<crate::GraphContract>(),
            &panel,
            state,
            session.has_graph_clipboard(),
            &acacia_editor::dock::controller::DockWindow::Floating(
                floating.get_panel_id().to_string(),
            ),
        );
    }
    let frames = acacia_editor_host::render_coordinator::VIEWPORT_SETTLE_FRAME_REQUESTS;
    actions.render().request_viewport(frames);
    actions.render().invalidate_asset_preview();
    actions.render().request_asset_preview(frames);
    actions.render().request_game_view(frames);
}

pub(super) fn project_window_menu(
    bridge: &EditorBridge,
    dock: &acacia_editor::dock::controller::DockState,
) {
    let rows = dock
        .window_menu_entries()
        .into_iter()
        .map(crate::dock::bind::window_menu_entry)
        .collect::<Vec<_>>();
    bridge.set_window_menu(ModelRc::new(VecModel::from(rows)));
}
