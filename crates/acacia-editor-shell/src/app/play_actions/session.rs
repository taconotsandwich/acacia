use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::console::{push_console_error, push_console_info};
use super::super::play_runtime::play_error_requires_script_build;
use super::super::ActionContext;

pub(super) fn wire_play_session_actions(window: &MainWindow, context: &ActionContext) {
    let bridge = window.global::<crate::EditorActions>();

    bridge.on_enter_play({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = context.play_presentation().apply(
                &window,
                context.ui().floating_windows(),
                PlayAction::Enter,
            );
            match result {
                Ok(_) => {}
                Err(err) => {
                    if play_error_requires_script_build(&err) {
                        let start = context.background().start_script_build_for_play(
                            &window,
                            context.session(),
                            context.ui(),
                        );
                        if start.worker_started {
                            push_console_info(
                                &window,
                                context.session(),
                                context.ui().floating_windows(),
                                "Play requires compiled scripts; running Build Scripts first."
                                    .to_string(),
                                "play",
                            );
                        } else {
                            push_console_error(
                                &window,
                                context.session(),
                                context.ui().floating_windows(),
                                format!(
                                    "Play requires compiled scripts, but {}",
                                    start.result.message
                                ),
                                "play",
                            );
                        }
                    } else {
                        push_console_error(
                            &window,
                            context.session(),
                            context.ui().floating_windows(),
                            err,
                            "play",
                        );
                    }
                }
            }
        }
    });

    bridge.on_exit_play({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = context.play_presentation().apply(
                &window,
                context.ui().floating_windows(),
                PlayAction::Stop,
            ) {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    err,
                    "play",
                );
            }
        }
    });
}
