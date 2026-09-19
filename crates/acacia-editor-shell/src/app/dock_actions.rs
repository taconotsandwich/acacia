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
    let before = acacia_editor_host::dock_windows::DockSnapshot::capture(&actions.dock().borrow());
    acacia_editor_host::dock_windows::complete_floating_window(
        &mut actions.dock().borrow_mut(),
        &mut actions.session().borrow_mut(),
        panel,
        Err(error),
    );
    let rollback = before.effects(&actions.dock().borrow());
    apply_effects(actions, window, rollback);
    with_dock(actions, window, |_| {});
    sync_console(window, actions.session(), actions.ui().floating_windows());
}

fn with_dock_save_result<T>(
    actions: &ActionContext,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState) -> T,
) -> T {
    let before = acacia_editor_host::dock_windows::DockSnapshot::capture(&actions.dock().borrow());
    let result = f(&mut actions.dock().borrow_mut());
    let effects = before.effects(&actions.dock().borrow());
    apply_effects(actions, window, effects);
    with_dock(actions, window, |_| {});
    if let Err(error) = actions.dock().borrow().save() {
        super::console::push_console_error(
            window,
            actions.session(),
            actions.ui().floating_windows(),
            format!("Failed to save dock layout: {error}"),
            "dock",
        );
    }
    result
}

fn apply_effects(
    actions: &ActionContext,
    window: &MainWindow,
    effects: acacia_editor_host::dock_windows::DockEffects,
) {
    use acacia_editor::dock::controller::DockWindow;
    for owner in effects.reset_input {
        actions.services().clear_window_input(&owner);
        actions.dock().borrow_mut().cancel_panel_drag(&owner);
        match owner {
            DockWindow::Main => {
                super::action_surface::ActionSurface::main(window)
                    .handle()
                    .clear_tree_drag();
                window.invoke_give_root_focus();
            }
            DockWindow::Floating(panel) => actions.ui().floating_windows().for_each(|floating| {
                if floating.get_panel_id().as_str() == panel {
                    super::action_surface::ActionSurface::floating(floating, window)
                        .handle()
                        .clear_tree_drag();
                    floating.invoke_give_root_focus();
                }
            }),
        }
        let mut session = actions.session().borrow_mut();
        session.cancel_hierarchy_drag();
        #[cfg(feature = "editor-package-acacia-ui")]
        session.cancel_ui_element_drag();
    }
    super::shell_actions::sync_input(window, actions);
    if actions.dock().borrow().panel_drag().is_none() {
        super::surface_sync::clear_panel_drag(window, actions.ui().floating_windows());
    }
    for panel in effects.close_windows {
        #[cfg(feature = "editor-package-acacia-graph")]
        actions
            .graph_surface()
            .close_window_menus(&DockWindow::Floating(panel.clone()));
        actions.ui().floating_windows().remove_panel(&panel);
    }
    for (panel, open) in effects
        .close_extensions
        .into_iter()
        .map(|id| (id, false))
        .chain(effects.open_extensions.into_iter().map(|id| (id, true)))
    {
        let result = if open {
            crate::managed_editor::open_window(&panel)
        } else {
            crate::managed_editor::close_window(&panel)
        };
        if let Err(error) = result {
            super::console::push_console_error(
                window,
                actions.session(),
                actions.ui().floating_windows(),
                format!("managed window '{panel}' lifecycle failed: {error}"),
                "managed editor",
            );
        }
    }
    for panel in effects.create_windows {
        if let Err(error) = actions
            .ui()
            .floating_windows()
            .show_panel(window, actions, &panel)
        {
            rollback_failed_float(window, actions, &panel, error);
        }
    }
}

pub(super) fn report_layout_save(result: std::io::Result<()>) {
    if let Err(error) = result {
        eprintln!("acacia-editor-shell: failed to save dock layout: {error}");
        tracing::error!("failed to save dock layout: {error}");
    }
}
