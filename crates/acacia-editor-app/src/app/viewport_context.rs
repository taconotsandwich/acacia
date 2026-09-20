use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;

use crate::MainWindow;
use acacia_editor::dock::controller::DockState;

use super::floating_windows::FloatingWindows;
use super::surface_sync::sync_hierarchies_surfaces;
use super::viewport_surfaces::set_viewport_context_kind_surfaces;
use super::VIEWPORT_SINGLE_FRAME_REQUEST;
use acacia_editor_host::render_coordinator::RenderCoordinator;

pub(super) fn sync_viewport_context_from_dock(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    session: &Rc<RefCell<EditorSession>>,
    render: &RenderCoordinator,
    floating_windows: &FloatingWindows,
) {
    let context = dock
        .borrow()
        .selected_hierarchy_context()
        .map(str::to_string);
    let Some(context) = context else {
        return;
    };
    set_viewport_context_kind_surfaces(window, floating_windows, context.as_str());
    let snapshot = session.borrow().snapshot();
    sync_hierarchies_surfaces(window, floating_windows, &snapshot);
    render.request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
}
