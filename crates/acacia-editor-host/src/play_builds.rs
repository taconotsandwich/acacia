use acacia_editor::project::{NativePluginBuildState, ScriptBuildState, native_plugin_build_state, script_build_state};
use std::path::Path;

/// Which of the project's two compiled halves the proactive gate found out of
/// date. Both are checked on every enter, because a project may author C# and
/// Rust at once and a prompt that named only one of them would send the user
/// round the loop twice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PendingPlayBuilds {
    /// The managed (C#) script build is missing or older than its sources.
    pub scripts: bool,
    /// A native plugin or project Play image needs a build.
    pub native_plugins: bool,
}

impl PendingPlayBuilds {
    /// Whether anything at all needs building before play.
    pub fn any(self) -> bool {
        self.scripts || self.native_plugins
    }
}

pub struct PlayBuildCheck {
    scripts: ScriptBuildState,
    native_plugins: NativePluginBuildState,
}

pub fn check_play_builds(project_dir: &Path) -> PlayBuildCheck {
    PlayBuildCheck {
        scripts: script_build_state(project_dir),
        native_plugins: native_plugin_build_state(project_dir),
    }
}

impl PlayBuildCheck {
    pub fn pending(&self) -> PendingPlayBuilds {
        PendingPlayBuilds {
            scripts: self.scripts.needs_rebuild(),
            native_plugins: self.native_plugins.needs_rebuild(),
        }
    }

    pub fn prompt(&self) -> Option<PlayBuildPrompt> {
        let pending = self.pending();
        pending.any().then(|| PlayBuildPrompt {
            title: title_for(pending),
            reason: compose_reason(
                pending.scripts.then(|| script_detail(&self.scripts)),
                pending
                    .native_plugins
                    .then(|| native_plugin_detail(&self.native_plugins)),
            ),
        })
    }
}

pub struct PlayBuildPrompt {
    pub title: &'static str,
    pub reason: String,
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
            format!("{} changed after the last script build", source_label(newest_source))
        }
        // `needs_rebuild` admits only Stale and NeverBuilt.
        _ => "the project's script sources have not been built yet".to_string(),
    }
}

fn native_plugin_detail(state: &NativePluginBuildState) -> String {
    match state {
        NativePluginBuildState::Stale { plugin, newest_source } => format!(
            "{} changed after the last build of native plugin '{plugin}'",
            source_label(newest_source)
        ),
        NativePluginBuildState::NeverBuilt { plugin } if plugin == "project-play" => {
            "the project Play image has not been built".to_string()
        }
        NativePluginBuildState::InvalidImage { plugin, reason } if plugin == "project-play" => {
            format!("the project Play image needs rebuilding: {reason}")
        }
        NativePluginBuildState::NeverBuilt { plugin } => {
            format!("native plugin '{plugin}' has not been built yet")
        }
        NativePluginBuildState::InvalidImage { plugin, reason } => {
            format!("native plugin '{plugin}' needs rebuilding: {reason}")
        }
        // The remaining states do not need rebuilding.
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

mod gate;
pub use gate::{PlayBuildGate, PlayBuildGateError, PlayBuildPoll};

#[cfg(test)]
#[path = "tests/play_builds.rs"]
mod tests;
