use std::path::Path;

use acacia_editor::project::{script_build_state, ScriptBuildState};
use slint::{ComponentHandle, SharedString};

use crate::{EditorActions, EditorBridge, MainWindow};

/// Raise the modal stale-script prompt when the project's compiled script build
/// no longer matches its C# sources, returning whether it was raised.
///
/// This is the proactive half of the stale-script story. The reactive half only
/// runs after a failed play-enter (see `play_error_requires_script_build`), which
/// cannot catch the worse case: a build that exists but predates its sources
/// enters play happily and silently runs the previously compiled code. Checking
/// before the enter turns both cases into one prompt.
///
/// A project with no C# sources is never interrupted: `script_build_state`
/// reports `NoSources` and this returns `false` without touching the bridge.
pub(in crate::app) fn prompt_script_rebuild_if_needed(
    window: &MainWindow,
    project_dir: &Path,
) -> bool {
    let state = script_build_state(project_dir);
    if !state.needs_rebuild() {
        return false;
    }
    let reason = match &state {
        ScriptBuildState::Stale { newest_source } => {
            // Name the file that outran the build: with several scripts open it is
            // the only part of the reason the user can act on.
            let source = newest_source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| newest_source.display().to_string());
            format!("{source} changed after the last script build.")
        }
        // `needs_rebuild` admits only Stale and NeverBuilt.
        _ => "The project's script sources have not been built yet.".to_string(),
    };
    let bridge = window.global::<EditorBridge>();
    bridge.set_script_rebuild_reason(SharedString::from(reason));
    bridge.set_script_rebuild_dialog_open(true);
    true
}

/// Dismiss the prompt. Shared by all three buttons so none can leave the overlay
/// latched over the editor.
fn close_script_rebuild_prompt(window: &MainWindow) {
    window
        .global::<EditorBridge>()
        .set_script_rebuild_dialog_open(false);
}

/// Wire the prompt's three buttons. `rebuild` runs the project's existing Build
/// Scripts flow with play deferred until the build succeeds; `play_anyway` enters
/// play against the output as it stands; Cancel only dismisses. Taking both
/// actions as closures keeps this free of the action context, so the prompt's
/// state transitions are exercised headlessly.
pub(in crate::app) fn wire_script_rebuild_prompt_actions(
    window: &MainWindow,
    rebuild: impl Fn(&MainWindow) + 'static,
    play_anyway: impl Fn(&MainWindow) + 'static,
) {
    let actions = window.global::<EditorActions>();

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
            if let Some(window) = weak.upgrade() {
                close_script_rebuild_prompt(&window);
            }
        }
    });
}
