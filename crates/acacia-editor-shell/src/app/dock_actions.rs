use super::action_surface::ActionSurface;
use super::console::sync_console;
use super::ActionContext;
use crate::MainWindow;
use acacia_editor::dock::controller::DockState;
use slint::ComponentHandle;

pub(super) mod drag;
mod layout;
mod panels;

pub(super) fn wire_dock(surface: ActionSurface<'_>, actions: &ActionContext) {
    layout::wire_dock_layout_actions(surface, actions);
    panels::wire_dock_panel_actions(surface, actions);
    drag::wire_panel_drag_actions(surface, actions);
}

fn with_dock(actions: &ActionContext, window: &MainWindow, f: impl FnOnce(&mut DockState)) {
    let mut state = actions.dock().borrow_mut();
    f(&mut state);
    crate::dock::bind::push_models(&mut state, window);
    actions.ui().floating_windows().for_each(|floating| {
        super::surface_projection::project_window_menu(
            &floating.global::<crate::EditorBridge>(),
            &state,
        )
    });
}

pub(super) fn with_dock_save(
    actions: &ActionContext,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState),
) {
    with_dock_save_result(actions, window, |state| {
        f(state);
    });
}

pub(super) fn rollback_failed_float(
    window: &MainWindow,
    actions: &ActionContext,
    panel: &str,
    error: String,
) {
    acacia_editor_host::dock_windows::complete_floating_window(
        &mut actions.dock().borrow_mut(),
        &mut actions.session().borrow_mut(),
        panel,
        Err(error),
    );
    with_dock(actions, window, |_| {});
    sync_console(window, actions.session(), actions.ui().floating_windows());
}

fn with_dock_save_result<T>(
    actions: &ActionContext,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState) -> T,
) -> T {
    let mut state = actions.dock().borrow_mut();
    let result = f(&mut state);
    crate::dock::bind::push_models(&mut state, window);
    actions.ui().floating_windows().for_each(|floating| {
        super::surface_projection::project_window_menu(
            &floating.global::<crate::EditorBridge>(),
            &state,
        )
    });
    report_layout_save(state.save());
    result
}

pub(super) fn report_layout_save(result: std::io::Result<()>) {
    if let Err(error) = result {
        eprintln!("acacia-editor-shell: failed to save dock layout: {error}");
        tracing::error!("failed to save dock layout: {error}");
    }
}
