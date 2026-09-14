use super::super::action_surface::ActionSurface;
use crate::{EditorActions, EditorBridge, MainWindow};
use acacia_editor_host::play_builds::{PendingPlayBuilds, PlayBuildCheck};
use slint::ComponentHandle;

pub(in crate::app) fn prompt_play_rebuild_if_needed(
    window: &MainWindow,
    check: PlayBuildCheck,
) -> PendingPlayBuilds {
    if let Some(prompt) = check.prompt() {
        let bridge = window.global::<EditorBridge>();
        bridge.set_script_rebuild_title(prompt.title.into());
        bridge.set_script_rebuild_reason(prompt.reason.into());
        bridge.set_script_rebuild_dialog_open(true);
    }
    check.pending()
}

/// Dismiss the prompt. Shared by all three buttons so none can leave the overlay
/// latched over the editor.
fn close_script_rebuild_prompt(window: &MainWindow) {
    window
        .global::<EditorBridge>()
        .set_script_rebuild_dialog_open(false);
}

/// Install the prompt's three button callbacks. `rebuild` runs whichever builds
/// the raiser found out of date, with play deferred until they succeed;
/// `play_anyway` enters play against the output as it stands; Cancel only
/// dismisses. This is plumbing under `wire_play_session_actions`, the installer
/// that derives both actions from the shared `ActionContext`; taking them as
/// closures keeps this half context-free, so the prompt's state transitions are
/// exercised headlessly.
pub(in crate::app) fn install_script_rebuild_decisions(
    surface: ActionSurface<'_>,
    rebuild: impl Fn(&MainWindow) + 'static,
    play_anyway: impl Fn(&MainWindow) + 'static,
    cancel: impl Fn() + 'static,
) {
    let window = surface.main_window();
    let actions = surface.global::<EditorActions>();

    actions.on_script_rebuild_confirm({
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            close_script_rebuild_prompt(&window);
            rebuild(&window);
        }
    });

    actions.on_script_rebuild_play_anyway({
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Dismiss first: the enter re-raises nothing, but a failed enter
            // reports on the console, which must not land behind the overlay.
            close_script_rebuild_prompt(&window);
            play_anyway(&window);
        }
    });

    actions.on_script_rebuild_cancel({
        let weak = window.as_weak();
        move || {
            cancel();
            if let Some(window) = weak.upgrade() {
                close_script_rebuild_prompt(&window);
            }
        }
    });
}
