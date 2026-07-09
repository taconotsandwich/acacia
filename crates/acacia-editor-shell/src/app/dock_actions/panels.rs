use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use super::{with_dock_save, with_dock_save_result};
use crate::app::console::push_console_error;
use crate::app::dock_floating::{remove_floating_panel, show_floating_panel};
use crate::app::managed_declarations::is_managed_window_id;

pub(super) fn wire_dock_panel_actions(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    managed_editor: &Rc<RefCell<crate::managed_editor::ManagedEditorDeclarations>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_toggle_panel({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let managed_editor = Rc::clone(managed_editor);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let was_floating = dock.borrow().is_floating(&panel);
            let was_mounted = dock.borrow().is_panel_mounted(&panel);
            with_dock_save(&dock, &window, |state| state.toggle_panel(&panel));
            let is_floating = dock.borrow().is_floating(&panel);
            let is_mounted = dock.borrow().is_panel_mounted(&panel);
            if was_floating && !is_floating {
                remove_floating_panel(&panel);
            }
            if !was_floating && is_floating {
                show_floating_panel(&window, &dock, &host, panel.as_str());
            }
            if is_managed_window_id(&managed_editor.borrow(), panel.as_str())
                && was_mounted != is_mounted
            {
                let result = if is_mounted {
                    crate::managed_editor::open_window(panel.as_str())
                } else {
                    crate::managed_editor::close_window(panel.as_str())
                };
                if let Err(err) = result {
                    push_console_error(
                        &window,
                        &host,
                        format!("managed window '{panel}' lifecycle failed: {err}"),
                        "managed editor",
                    );
                }
            }
        }
    });

    bridge.on_drop_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |leaf, panel, nx, ny| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.drop_panel(leaf.max(0) as usize, &panel, nx, ny)
            });
        }
    });

    bridge.on_dock_floating_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let docked = with_dock_save_result(&dock, &window, |state| {
                state.dock_floating_panel(panel.as_str())
            });
            if docked {
                remove_floating_panel(panel.as_str());
            }
        }
    });
}
