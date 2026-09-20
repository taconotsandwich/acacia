use std::rc::Rc;

use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::MainWindow;

use super::super::action_surface::ActionSurface;
use super::super::console::push_console_error;
use super::super::ActionContext;
use super::script_prompt::{install_script_rebuild_decisions, show_rebuild_prompt};
use acacia_editor_host::play_presentation::PlayBuildProgress;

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

pub(super) fn wire_play_session_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();

    let check_timer = Rc::new(slint::Timer::default());

    install_script_rebuild_decisions(surface, {
        let context = context.clone();
        move |window, decision| {
            let result = super::presentation::present(
                window,
                context.ui().floating_windows(),
                context.play_presentation(),
                |play, surface| play.decide_rebuild(decision, context.background(), surface),
            );
            present_build_result(window, &context, result);
        }
    });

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
                    let Some(window) = weak.upgrade() else {
                        context.play_presentation().cancel_build_check();
                        if let Some(timer) = weak_timer.upgrade() {
                            timer.stop();
                        }
                        return;
                    };
                    let result = super::presentation::present(
                        &window,
                        context.ui().floating_windows(),
                        context.play_presentation(),
                        |play, surface| play.advance_build_check(context.background(), surface),
                    );
                    if matches!(result, Ok(PlayBuildProgress::Waiting)) {
                        return;
                    }
                    if let Some(timer) = weak_timer.upgrade() {
                        timer.stop();
                    }
                    match result {
                        Ok(PlayBuildProgress::Prompt(prompt)) => {
                            show_rebuild_prompt(&window, prompt)
                        }
                        Ok(PlayBuildProgress::Started(start)) => {
                            present_build_result(&window, &context, Ok(start))
                        }
                        Err(error) => present_build_result(&window, &context, Err(error)),
                        _ => {}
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
