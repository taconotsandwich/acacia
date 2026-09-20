use super::super::action_surface::ActionSurface;
use crate::{EditorActions, EditorBridge, MainWindow};
use acacia_editor_host::play_builds::PlayBuildPrompt;
use acacia_editor_host::play_presentation::RebuildDecision;
use slint::ComponentHandle;
use std::rc::Rc;

pub(in crate::app) fn show_rebuild_prompt(window: &MainWindow, prompt: PlayBuildPrompt) {
    let bridge = window.global::<EditorBridge>();
    bridge.set_script_rebuild_title(prompt.title.into());
    bridge.set_script_rebuild_reason(prompt.reason.into());
    bridge.set_script_rebuild_dialog_open(true);
}

pub(in crate::app) fn install_script_rebuild_decisions(
    surface: ActionSurface<'_>,
    decide: impl Fn(&MainWindow, RebuildDecision) + 'static,
) {
    let window = surface.main_window();
    let actions = surface.global::<EditorActions>();
    let decide = Rc::new(decide);
    let callback = |decision| {
        let weak = window.as_weak();
        let decide = Rc::clone(&decide);
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<EditorBridge>()
                    .set_script_rebuild_dialog_open(false);
                decide(&window, decision);
            }
        }
    };
    actions.on_script_rebuild_confirm(callback(RebuildDecision::Build));
    actions.on_script_rebuild_play_anyway(callback(RebuildDecision::PlayAnyway));
    actions.on_script_rebuild_cancel(callback(RebuildDecision::Cancel));
}
