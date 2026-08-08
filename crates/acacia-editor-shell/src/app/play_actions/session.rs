use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::action_surface::ActionSurface;
use super::super::background_work::ScriptBuildStart;
use super::super::console::{push_console_error, push_console_info};
use super::super::play_runtime::{
    play_error_requires_native_plugin_build, play_error_requires_script_build,
};
use super::super::ActionContext;
use super::script_prompt::{
    install_script_rebuild_decisions, prompt_play_rebuild_if_needed, PendingPlayBuilds,
};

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
    let start =
        context
            .background()
            .start_script_build_for_play(window, context.session(), context.ui());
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
    let start = context.background().start_native_plugin_build_for_play(
        window,
        context.session(),
        context.ui(),
        follow_up_script_build,
    );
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
/// matching build job when the backend reports missing script metadata or an
/// unbuilt native plugin.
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
            } else if play_error_requires_native_plugin_build(&err) {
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
                    err,
                    "play",
                );
            }
        }
    }
}

pub(super) fn wire_play_session_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    // What the last raised prompt found out of date, so Rebuild starts exactly
    // those builds. Measured by the raiser and read by the confirm closure, which
    // are separate callbacks - re-measuring inside the confirm would race the very
    // rebuild the user just asked for.
    let pending = Rc::new(Cell::new(PendingPlayBuilds::default()));

    install_script_rebuild_decisions(
        surface,
        {
            let context = context.clone();
            let pending = Rc::clone(&pending);
            move |window| {
                start_pending_builds_then_play(window, &context, pending.get());
            }
        },
        {
            let context = context.clone();
            move |window| apply_play_enter(window, &context)
        },
    );

    bridge.on_enter_play({
        let context = context.clone();
        let pending = Rc::clone(&pending);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Proactive gate: a build that predates its sources would either fail
            // the enter outright or, worse, succeed and silently run the
            // previously compiled code. Ask before entering; the reactive path
            // inside `apply_play_enter` stays as the backstop for everything else.
            let project_dir = PathBuf::from(context.session().borrow().project_path());
            let needed = prompt_play_rebuild_if_needed(&window, &project_dir);
            pending.set(needed);
            if needed.any() {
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
