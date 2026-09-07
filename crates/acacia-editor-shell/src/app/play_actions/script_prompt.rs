use std::path::Path;

use acacia_editor::project::{
    native_plugin_build_state, script_build_state, NativePluginBuildState, ScriptBuildState,
};
use slint::{ComponentHandle, SharedString};

use crate::{EditorActions, EditorBridge, MainWindow};

use super::super::action_surface::ActionSurface;

/// Which of the project's two compiled halves the proactive gate found out of
/// date. Both are checked on every enter, because a project may author C# and
/// Rust at once and a prompt that named only one of them would send the user
/// round the loop twice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::app) struct PendingPlayBuilds {
    /// The managed (C#) script build is missing or older than its sources.
    pub(in crate::app) scripts: bool,
    /// At least one native plugin crate is missing or older than its sources.
    pub(in crate::app) native_plugins: bool,
}

impl PendingPlayBuilds {
    /// Whether anything at all needs building before play.
    pub(in crate::app) fn any(self) -> bool {
        self.scripts || self.native_plugins
    }
}

pub(in crate::app) struct PlayBuildCheck {
    scripts: ScriptBuildState,
    native_plugins: NativePluginBuildState,
}

pub(in crate::app) fn check_play_builds(project_dir: &Path) -> PlayBuildCheck {
    PlayBuildCheck {
        scripts: script_build_state(project_dir),
        native_plugins: native_plugin_build_state(project_dir),
    }
}

/// Raise the modal rebuild prompt when the project's compiled output no longer
/// matches its sources, returning what it found out of date (nothing, when the
/// prompt was not raised).
///
/// This is the proactive half of the stale-build story. The reactive half only
/// runs after a failed play-enter (see `play_error_requires_native_plugin_build`),
/// which cannot catch the worse case:
/// a build that exists but predates its sources enters play happily and silently
/// runs the previously compiled code. Checking before the enter turns both cases
/// into one prompt.
///
/// A project with neither C# sources nor native plugins is never interrupted:
/// both state probes report "nothing here" and this returns an empty set without
/// touching the bridge.
pub(in crate::app) fn prompt_play_rebuild_if_needed(
    window: &MainWindow,
    check: PlayBuildCheck,
) -> PendingPlayBuilds {
    let PlayBuildCheck {
        scripts,
        native_plugins,
    } = check;
    let pending = PendingPlayBuilds {
        scripts: scripts.needs_rebuild(),
        native_plugins: native_plugins.needs_rebuild(),
    };
    if !pending.any() {
        return PendingPlayBuilds::default();
    }
    let reason = compose_reason(
        pending.scripts.then(|| script_detail(&scripts)),
        pending
            .native_plugins
            .then(|| native_plugin_detail(&native_plugins)),
    );
    let bridge = window.global::<EditorBridge>();
    bridge.set_script_rebuild_title(SharedString::from(title_for(pending)));
    bridge.set_script_rebuild_reason(SharedString::from(reason));
    bridge.set_script_rebuild_dialog_open(true);
    pending
}

/// The prompt's heading, which has to name what is actually stale: a Rust-only
/// project asked to "Rebuild Scripts" would look like the editor had confused
/// itself with someone else's project.
fn title_for(pending: PendingPlayBuilds) -> &'static str {
    match (pending.scripts, pending.native_plugins) {
        (true, true) => "Rebuild Scripts and Plugins",
        (false, true) => "Rebuild Plugins",
        _ => "Rebuild Scripts",
    }
}

/// Join the per-half details into the single sentence the prompt shows, with the
/// leading character upper-cased so each detail can be written as a fragment.
fn compose_reason(scripts: Option<String>, native_plugins: Option<String>) -> String {
    let joined = match (scripts, native_plugins) {
        (Some(scripts), Some(native_plugins)) => format!("{scripts}, and {native_plugins}."),
        (Some(only), None) | (None, Some(only)) => format!("{only}."),
        (None, None) => String::new(),
    };
    let mut chars = joined.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => joined,
    }
}

fn script_detail(state: &ScriptBuildState) -> String {
    match state {
        ScriptBuildState::Stale { newest_source } => {
            format!(
                "{} changed after the last script build",
                source_label(newest_source)
            )
        }
        // `needs_rebuild` admits only Stale and NeverBuilt.
        _ => "the project's script sources have not been built yet".to_string(),
    }
}

fn native_plugin_detail(state: &NativePluginBuildState) -> String {
    match state {
        NativePluginBuildState::Stale {
            plugin,
            newest_source,
        } => format!(
            "{} changed after the last build of native plugin '{plugin}'",
            source_label(newest_source)
        ),
        NativePluginBuildState::NeverBuilt { plugin } => {
            format!("native plugin '{plugin}' has not been built yet")
        }
        // `needs_rebuild` admits only Stale and NeverBuilt.
        _ => "the project's native plugins have not been built yet".to_string(),
    }
}

/// Name the file that outran the build: with several sources open it is the only
/// part of the reason the user can act on.
fn source_label(newest_source: &Path) -> String {
    newest_source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| newest_source.display().to_string())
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
            if let Some(window) = weak.upgrade() {
                close_script_rebuild_prompt(&window);
            }
        }
    });
}
