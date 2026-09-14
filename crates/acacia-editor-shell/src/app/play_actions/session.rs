use std::rc::Rc;

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::action_surface::ActionSurface;
use super::super::console::{push_console_error, push_console_info};
use super::super::ActionContext;
use super::script_prompt::{install_script_rebuild_decisions, prompt_play_rebuild_if_needed};
use acacia_editor_host::builds::{BuildFollowUp, ScriptBuildStart};
use acacia_editor_host::play_builds::{PendingPlayBuilds, PlayBuildPoll};
use acacia_editor_host::play_runtime::play_error_requires_native_plugin_build;

/// Report a started-or-not build on the console in the wording the play flow uses:
/// the reason it was needed, then either the build that is now running or why it
/// could not start.
fn report_build_start(
    window: &MainWindow,
    context: &ActionContext,
    reason: &str,
    label: &str,
    start: &ScriptBuildStart,
) {
    if start.worker_started {
        push_console_info(
            window,
            context.session(),
            context.ui().floating_windows(),
            format!("{reason}; running {label} first."),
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

/// Start the Build Scripts job that the stale-build prompt and the post-failure
/// recovery both use, with play deferred until the build succeeds, and report the
/// outcome on the console.
fn start_script_build_then_play(window: &MainWindow, context: &ActionContext, reason: &str) {
    let start = super::super::background_work::start_script_build(window, context, true);
    report_build_start(window, context, reason, "Build Scripts", &start);
}

/// Start the Build Plugins job with play deferred until it succeeds, optionally
/// chaining a Build Scripts job behind it when the project's managed half is out
/// of date too.
fn start_native_plugin_build_then_play(
    window: &MainWindow,
    context: &ActionContext,
    reason: &str,
    follow_up_script_build: bool,
) {
    let follow_up = if follow_up_script_build {
        BuildFollowUp::ScriptsThenPlay
    } else {
        BuildFollowUp::Play
    };
    let start =
        super::super::background_work::start_native_plugin_build(window, context, follow_up);
    let label = if follow_up_script_build {
        "Build Plugins and Build Scripts"
    } else {
        "Build Plugins"
    };
    report_build_start(window, context, reason, label, &start);
}

/// Run whichever builds the proactive prompt found out of date, with play deferred
/// until they succeed. Both halves stale means one chained run, so the user is
/// asked once and play waits for the whole thing.
fn start_pending_builds_then_play(
    window: &MainWindow,
    context: &ActionContext,
    pending: PendingPlayBuilds,
) {
    let reason = "Play needs an up-to-date build";
    if pending.native_plugins {
        start_native_plugin_build_then_play(window, context, reason, pending.scripts);
    } else if pending.scripts {
        start_script_build_then_play(window, context, "Play needs an up-to-date script build");
    }
}

/// Enter play against the compiled output as it stands, recovering through the
/// native plugin build when the backend reports an unbuilt plugin. A refusal
/// over missing compiled scripts is reported instead of rebuilt: the script
/// build is the C# package's own action and is never started behind the user.
fn apply_play_enter(window: &MainWindow, context: &ActionContext) {
    let result = super::presentation::present(
        window,
        context.ui().floating_windows(),
        context.play_presentation(),
        |play, surface| play.apply(surface, PlayAction::Enter),
    );
    match result {
        Ok(_) => {}
        Err(err) => {
            if play_error_requires_native_plugin_build(err.play_error()) {
                start_native_plugin_build_then_play(
                    window,
                    context,
                    "Play requires compiled native plugins",
                    false,
                );
            } else {
                push_console_error(
                    window,
                    context.session(),
                    context.ui().floating_windows(),
                    err.to_string(),
                    "play",
                );
            }
        }
    }
}

pub(super) fn wire_play_session_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    let check_timer = Rc::new(slint::Timer::default());

    install_script_rebuild_decisions(
        surface,
        {
            let context = context.clone();
            move |window| {
                if let Some(pending) = context.play_presentation().take_pending_builds() {
                    start_pending_builds_then_play(window, &context, pending);
                }
            }
        },
        {
            let context = context.clone();
            move |window| {
                if context.play_presentation().take_pending_builds().is_some() {
                    apply_play_enter(window, &context);
                }
            }
        },
        {
            let context = context.clone();
            move || context.play_presentation().cancel_build_check()
        },
    );

    bridge.on_enter_play({
        let context = context.clone();
        let check_timer = Rc::clone(&check_timer);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            match context.play_presentation().begin_build_check() {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    push_console_error(
                        &window,
                        context.session(),
                        context.ui().floating_windows(),
                        error,
                        "play",
                    );
                    return;
                }
            }
            let weak = weak.clone();
            let context = context.clone();
            let weak_timer = Rc::downgrade(&check_timer);
            check_timer.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_millis(25),
                move || {
                    let result = context.play_presentation().poll_build_check();
                    if matches!(result, PlayBuildPoll::Pending) {
                        return;
                    }
                    if let Some(timer) = weak_timer.upgrade() {
                        timer.stop();
                    }
                    let PlayBuildPoll::Ready(result) = result else {
                        return;
                    };
                    let Some(window) = weak.upgrade() else {
                        return;
                    };
                    let check = match result {
                        Ok(check) => check,
                        Err(error) => {
                            push_console_error(
                                &window,
                                context.session(),
                                context.ui().floating_windows(),
                                error.to_string(),
                                "play",
                            );
                            return;
                        }
                    };
                    let needed = prompt_play_rebuild_if_needed(&window, check);
                    if !needed.any() {
                        apply_play_enter(&window, &context);
                    }
                },
            );
        }
    });

    bridge.on_exit_play({
        let context = context.clone();
        let check_timer = Rc::clone(&check_timer);
        let weak = window.as_weak();
        move || {
            check_timer.stop();
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = super::presentation::present(
                &window,
                context.ui().floating_windows(),
                context.play_presentation(),
                |play, surface| play.apply(surface, PlayAction::Stop),
            ) {
                push_console_error(
                    &window,
                    context.session(),
                    context.ui().floating_windows(),
                    err.to_string(),
                    "play",
                );
            }
        }
    });
}
