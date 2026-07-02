use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use super::{with_dock, with_dock_save};
use crate::app::viewport_surfaces::sync_viewport_context_from_dock;

pub(super) fn wire_dock_layout_actions(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_dock_area_resized({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |w, h| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| state.set_area(w, h));
        }
    });

    bridge.on_dock_area_origin({
        let dock = Rc::clone(dock);
        move |x, y| {
            dock.borrow_mut().set_area_origin(x, y);
        }
    });

    bridge.on_select_tab({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |leaf, tab| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.select_tab(leaf.max(0) as usize, tab.max(0) as usize)
            });
            sync_viewport_context_from_dock(&window, &dock, &host, &viewport_frame_requests);
        }
    });

    bridge.on_drag_splitter({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |index, cursor| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| {
                state.drag_splitter(index.max(0) as usize, cursor)
            });
        }
    });

    bridge.on_reset_layout({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| state.reset());
        }
    });

    bridge.on_save_layout({
        let dock = Rc::clone(dock);
        move || {
            dock.borrow().save();
        }
    });
}
