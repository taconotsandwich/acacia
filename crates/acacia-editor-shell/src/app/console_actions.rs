use acacia_console::CommandResult;
use acacia_editor::state::ConsoleEntry;
use slint::ComponentHandle;

use crate::LogContract;

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::console::sync_console;
use super::ActionContext;

pub(super) fn wire_console_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let log = surface.global::<LogContract>();

    log.on_select_log({
        let context = context.clone();
        let weak = window.as_weak();
        move |index| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.session().borrow().log_view().select(index);
            sync_console(&window, context.session(), context.ui().floating_windows());
        }
    });

    log.on_set_log_options({
        let context = context.clone();
        let weak = window.as_weak();
        move |info, warn, error, collapse| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.session().borrow_mut().log_view_mut().set_options(
                acacia_editor::presentation::activity::LogOptions {
                    show_info: info,
                    show_warn: warn,
                    show_error: error,
                    collapse_duplicates: collapse,
                },
            );
            sync_console(&window, context.session(), context.ui().floating_windows());
        }
    });

    log.on_clear_log({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.clear_console());
        }
    });

    // Run a console command against the viewport's preview world, echoing the
    // command and its result into the same console the engine logs feed.
    log.on_submit_command({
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
