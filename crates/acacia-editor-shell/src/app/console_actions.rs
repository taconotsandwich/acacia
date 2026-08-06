use acacia_console::CommandResult;
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use crate::EditorBridge;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::console::sync_console;
use super::ActionContext;

pub(super) fn wire_console_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();

    actions.on_select_log({
        let context = context.clone();
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_selected_log_index(index);
            sync_console(&window, context.session(), context.ui().floating_windows());
        }
    });

    actions.on_set_log_options({
        let context = context.clone();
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
            sync_console(&window, context.session(), context.ui().floating_windows());
        }
    });

    actions.on_clear_log({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_selected_log_index(-1);
            run_command(&context, &window, |session| session.clear_console());
        }
    });

    // Run a console command against the viewport's preview world, echoing the
    // command and its result into the same console the engine logs feed.
    actions.on_submit_command({
        let context = context.clone();
        let weak = window.as_weak();
        move |input| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let input = input.trim().to_string();
            if input.is_empty() {
                return;
            }
            let result = context.render().execute_viewport_command(&input);
            {
                let mut session = context.session().borrow_mut();
                session.push_console_entry(ConsoleEntry::info(format!("> {input}"), "command"));
                match result {
                    CommandResult::Ok(Some(msg)) => {
                        session.push_console_entry(ConsoleEntry::info(msg, "command"))
                    }
                    CommandResult::Ok(None) => {}
                    CommandResult::Error(err) => {
                        session.push_console_entry(ConsoleEntry::error(err, "command"))
                    }
                }
            }
            sync_console(&window, context.session(), context.ui().floating_windows());
        }
    });
}
