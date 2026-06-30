use std::cell::RefCell;
use std::rc::Rc;

use acacia_console::CommandResult;
use acacia_editor::host::EditorHost;
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;

use super::command_helpers::run_command;
use super::console::sync_console;

pub(super) fn wire_console_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_select_log({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_selected_log_index(index);
            sync_console(&window, &host);
        }
    });

    bridge.on_set_log_options({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |info, warn, error, collapse| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_log_show_info(info);
            bridge.set_log_show_warn(warn);
            bridge.set_log_show_error(error);
            bridge.set_log_collapse_duplicates(collapse);
            sync_console(&window, &host);
        }
    });

    bridge.on_clear_log({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_selected_log_index(-1);
            run_command(&host, &window, |service| service.clear_console());
        }
    });

    // Run a console command against the viewport's preview world, echoing the
    // command and its result into the same console the engine logs feed.
    bridge.on_submit_command({
        let host = Rc::clone(host);
        let renderer = Rc::clone(renderer);
        let weak = window.as_weak();
        move |input| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let input = input.trim().to_string();
            if input.is_empty() {
                return;
            }
            let result = renderer.borrow_mut().execute_command(&input);
            {
                let mut host = host.borrow_mut();
                host.service_mut()
                    .push_console_entry(ConsoleEntry::info(format!("> {input}"), "command"));
                match result {
                    CommandResult::Ok(Some(msg)) => host
                        .service_mut()
                        .push_console_entry(ConsoleEntry::info(msg, "command")),
                    CommandResult::Ok(None) => {}
                    CommandResult::Error(err) => host
                        .service_mut()
                        .push_console_entry(ConsoleEntry::error(err, "command")),
                }
            }
            sync_console(&window, &host);
        }
    });
}
