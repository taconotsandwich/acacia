use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::super::command_helpers::run_command;
use super::super::inspector_helpers::reparent_mark_status;

pub(super) fn wire_inspector_reparent_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let actions = window.global::<crate::EditorActions>();
    let reparent_source: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    actions.on_mark_reparent_source({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (selected_id, selected_name) = {
                let host = host.borrow();
                let snapshot = host.service().snapshot();
                (snapshot.selected_node_id, snapshot.selected_node_name)
            };
            if selected_id.is_empty() {
                *reparent_source.borrow_mut() = None;
                let bridge = window.global::<EditorBridge>();
                bridge.set_reparent_mark_status(SharedString::from(""));
                bridge.set_reparent_marked_node_id(SharedString::from(""));
            } else {
                let bridge = window.global::<EditorBridge>();
                bridge.set_reparent_mark_status(SharedString::from(
                    reparent_mark_status(&selected_name).as_str(),
                ));
                bridge.set_reparent_marked_node_id(SharedString::from(selected_id.as_str()));
                *reparent_source.borrow_mut() = Some(selected_id);
            }
        }
    });

    actions.on_move_into_selected({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        let reparent_source = Rc::clone(&reparent_source);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(source) = reparent_source.borrow().clone() else {
                return;
            };
            let target = host.borrow().service().snapshot().selected_node_id;
            if target.is_empty() {
                return;
            }
            run_command(&host, &window, move |service| {
                service.reparent_node(&source, Some(&target))
            });
            *reparent_source.borrow_mut() = None;
            let bridge = window.global::<EditorBridge>();
            bridge.set_reparent_mark_status(SharedString::from(""));
            bridge.set_reparent_marked_node_id(SharedString::from(""));
        }
    });
}
