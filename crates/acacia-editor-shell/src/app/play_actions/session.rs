use std::path::PathBuf;

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::console::{push_console_error, push_console_info};
use super::super::play_runtime::play_error_requires_script_build;
use super::super::ActionContext;
use super::script_prompt::{prompt_script_rebuild_if_needed, wire_script_rebuild_prompt_actions};

/// Start the Build Scripts job that the stale-script prompt and the post-failure
/// recovery both use, with play deferred until the build succeeds, and report the
/// outcome on the console.
fn start_script_build_then_play(window: &MainWindow, context: &ActionContext, reason: &str) {
    let start =
        context
            .background()
            .start_script_build_for_play(window, context.session(), context.ui());
    if start.worker_started {
        push_console_info(
            window,
            context.session(),
            context.ui().floating_windows(),
            format!("{reason}; running Build Scripts first."),
            "play",
        );
    } else {
        push_console_error(
            window,
            context.session(),
            context.ui().floating_windows(),
            format!("{reason}, but {}", start.result.message),
            "play",
        );
    }
}

/// Enter play against the compiled output as it stands, recovering through a
/// Build Scripts job when the backend reports missing script metadata.
fn apply_play_enter(window: &MainWindow, context: &ActionContext) {
    let result = context.play_presentation().apply(
        window,
        context.ui().floating_windows(),
        PlayAction::Enter,
    );
    match result {
        Ok(_) => {}
        Err(err) => {
            if play_error_requires_script_build(&err) {
                start_script_build_then_play(window, context, "Play requires compiled scripts");
            } else {
                push_console_error(
                    window,
                    context.session(),
                    context.ui().floating_windows(),
                    err,
                    "play",
                );
            }
        }
    }
}

pub(super) fn wire_play_session_actions(window: &MainWindow, context: &ActionContext) {
    let bridge = window.global::<crate::EditorActions>();

    wire_script_rebuild_prompt_actions(
        window,
        {
            let context = context.clone();
            move |window| {
                start_script_build_then_play(
                    window,
                    &context,
                    "Play needs an up-to-date script build",
                );
            }
        },
        {
            let context = context.clone();
            move |window| apply_play_enter(window, &context)
        },
    );

    bridge.on_enter_play({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Proactive gate: a script build that predates its sources would
            // either fail the enter outright or, worse, succeed and silently run
            // the previously compiled code. Ask before entering; the reactive
            // path inside `apply_play_enter` stays as the backstop for
            // everything else.
            let project_dir = PathBuf::from(context.session().borrow().project_path());
            if prompt_script_rebuild_if_needed(&window, &project_dir) {
                return;
            }
            apply_play_enter(&window, &context);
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
