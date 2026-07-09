use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::super::viewport_reflect::{end_timeline_scrub, preview_timeline_at};

pub(super) fn wire_timeline_scrub_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_timeline_scrub({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |time| {
            if weak.upgrade().is_none() {
                return;
            }
            preview_timeline_at(&host, time);
        }
    });

    bridge.on_timeline_scrub_end({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            end_timeline_scrub(&window, &host);
        }
    });
}
