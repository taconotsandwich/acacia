use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::dock::bind::DockState;
use crate::MainWindow;

mod drag;
mod layout;
mod panels;

pub(super) fn wire_dock(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    managed_editor: &Rc<RefCell<crate::managed_editor::ManagedEditorDeclarations>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    layout::wire_dock_layout_actions(window, dock, host, viewport_frame_requests);
    panels::wire_dock_panel_actions(window, dock, host, managed_editor);
    drag::wire_panel_drag_actions(window, dock, host);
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
