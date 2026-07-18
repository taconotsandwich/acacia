use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;
use super::super::surface_sync::sync_inspector_surfaces;

pub(super) fn wire_inspector_view_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_set_inspector_locked({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |locked| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_locked(locked)
            });
        }
    });

    bridge.on_set_inspector_debug({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |debug| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_inspector_debug(debug)
            });
        }
    });

    bridge.on_component_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_component_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    bridge.on_toggle_section_fold({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |fold_key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let fold_key = fold_key.to_string();
            run_command(&host, &window, move |service| {
                service.toggle_section_fold(&fold_key)
            });
        }
    });

    bridge.on_set_all_sections_folded({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |collapsed| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, move |service| {
                service.set_all_sections_folded(collapsed)
            });
        }
    });
}
