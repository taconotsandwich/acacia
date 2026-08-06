use std::cell::RefCell;
use std::rc::Rc;

use super::action_surface::ActionSurface;
use super::console::push_console_error;
use super::ActionContext;
use crate::dock::bind::DockState;
use crate::MainWindow;

mod drag;
mod layout;
mod panels;

pub(super) fn wire_dock(surface: ActionSurface<'_>, actions: &ActionContext) {
    layout::wire_dock_layout_actions(surface, actions);
    panels::wire_dock_panel_actions(surface, actions);
    drag::wire_panel_drag_actions(surface, actions);
}

fn with_dock(dock: &Rc<RefCell<DockState>>, window: &MainWindow, f: impl FnOnce(&mut DockState)) {
    let mut state = dock.borrow_mut();
    f(&mut state);
    state.push_models(window);
}

pub(super) fn with_dock_save(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState),
) {
    with_dock_save_result(dock, window, |state| {
        f(state);
    });
}

pub(super) fn rollback_failed_float(
    window: &MainWindow,
    actions: &ActionContext,
    panel: &str,
    error: String,
) {
    with_dock_save(actions.dock(), window, |state| {
        state.dock_floating_panel(panel);
    });
    push_console_error(
        window,
        actions.session(),
        actions.ui().floating_windows(),
        error,
        "dock",
    );
}

fn with_dock_save_result<T>(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState) -> T,
) -> T {
    let mut state = dock.borrow_mut();
    let result = f(&mut state);
    state.push_models(window);
    state.save();
    result
}
