use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::console::push_console_error;
use super::super::surface_sync::sync_hierarchies_surfaces;
use super::super::viewport_surfaces::{
    is_known_viewport_context_kind, set_viewport_context_kind_surfaces,
};
use super::super::{request_viewport_frames, VIEWPORT_SETTLE_FRAME_REQUESTS};

pub(super) fn wire_world_context_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();
    let actions = window.global::<crate::EditorActions>();

    actions.on_run_managed_command({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |command_id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let command_id = command_id.to_string();
            if let Err(err) = crate::managed_editor::execute_command(command_id.as_str()) {
                push_console_error(
                    &window,
                    &host,
                    format!("managed command '{command_id}' failed: {err}"),
                    "managed editor",
                );
            }
        }
    });

    bridge.on_set_viewport_context({
        let host = Rc::clone(host);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let kind = kind.to_string();
            if !is_known_viewport_context_kind(kind.as_str()) {
                return;
            }
            set_viewport_context_kind_surfaces(&window, kind.as_str());
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&viewport_frame_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
    });
}
