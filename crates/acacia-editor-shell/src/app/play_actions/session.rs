use std::rc::Rc;

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::action_surface::ActionSurface;
use super::super::console::push_console_error;
use super::super::ActionContext;
use super::script_prompt::{install_script_rebuild_decisions, prompt_play_rebuild_if_needed};
use acacia_editor_host::play_builds::PlayBuildPoll;

fn present_build_result(
    window: &MainWindow,
    context: &ActionContext,
    result: Result<
        Option<acacia_editor_host::builds::ScriptBuildStart>,
        acacia_editor_host::play_runtime::PlayActionError,
    >,
) {
    match result {
        Ok(Some(start)) => super::super::background_work::sync_build_start(window, context, &start),
        Ok(None) => {}
        Err(error) => push_console_error(
            window,
            context.session(),
            context.ui().floating_windows(),
            error.to_string(),
            "play",
        ),
    }
}

fn apply_play_enter(window: &MainWindow, context: &ActionContext) {
    let result = super::presentation::present(
        window,
        context.ui().floating_windows(),
        context.play_presentation(),
        |play, surface| play.enter_or_build_native_plugins(context.background(), surface),
    );
    present_build_result(window, context, result);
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
                    let result = super::presentation::present(
                        window,
                        context.ui().floating_windows(),
                        context.play_presentation(),
                        |play, surface| {
                            play.build_then_play(context.background(), pending, surface)
                        },
                    );
                    present_build_result(window, &context, result);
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
