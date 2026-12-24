use crate::builds::BuildRoles;
use acacia_asset::RuntimeRole;
use acacia_editor::project::{NativePluginBuildState, ScriptBuildState, native_plugin_build_state, script_build_state};
use std::path::Path;

/// Which of the project's two compiled halves the proactive gate found out of
/// date, and for which of the roles Play starts. Both halves are checked on
/// every enter, because a project may author C# and Rust at once and a prompt
/// that named only one of them would send the user round the loop twice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PendingPlayBuilds {
    /// The roles whose managed (C#) script build is missing or older than its
    /// sources.
    pub scripts: BuildRoles,
    /// The roles for which a native plugin or project Play image needs a build.
    pub native_plugins: BuildRoles,
}

impl PendingPlayBuilds {
    /// Whether anything at all needs building before play.
    pub fn any(self) -> bool {
        self.scripts.with(self.native_plugins).any()
    }

    /// These builds and those of `other`.
    pub(crate) fn with(self, other: Self) -> Self {
        Self {
            scripts: self.scripts.with(other.scripts),
            native_plugins: self.native_plugins.with(other.native_plugins),
        }
    }
}

/// How the builds of each role Play is about to start stand, the client's
/// first.
pub struct PlayBuildCheck {
    roles: Vec<RoleBuilds>,
}

struct RoleBuilds {
    role: RuntimeRole,
    scripts: ScriptBuildState,
    native_plugins: NativePluginBuildState,
}

pub fn check_play_builds(project_dir: &Path, roles: BuildRoles) -> PlayBuildCheck {
    let states = roles.iter().map(|role| RoleBuilds {
        role,
        scripts: script_build_state(project_dir, role),
        native_plugins: native_plugin_build_state(project_dir, role),
    });
    PlayBuildCheck {
        roles: states.collect(),
    }
}

impl PlayBuildCheck {
    /// The builds that are missing or older than their sources.
    pub fn pending(&self) -> PendingPlayBuilds {
        self.builds_where(ScriptBuildState::needs_rebuild, NativePluginBuildState::needs_rebuild)
    }

    /// The builds a game cannot start without. One that is only older than its
    /// sources still plays.
    pub(crate) fn missing(&self) -> PendingPlayBuilds {
        self.builds_where(
            |scripts| matches!(scripts, ScriptBuildState::NeverBuilt),
            |native_plugins| {
                matches!(
                    native_plugins,
                    NativePluginBuildState::NeverBuilt { .. } | NativePluginBuildState::InvalidImage { .. }
                )
            },
        )
    }

    fn builds_where(
        &self,
        scripts: fn(&ScriptBuildState) -> bool,
        native_plugins: fn(&NativePluginBuildState) -> bool,
    ) -> PendingPlayBuilds {
        let mut found = PendingPlayBuilds::default();
        for builds in &self.roles {
            let role = BuildRoles::from(builds.role);
            if scripts(&builds.scripts) {
                found.scripts = found.scripts.with(role);
            }
            if native_plugins(&builds.native_plugins) {
                found.native_plugins = found.native_plugins.with(role);
            }
        }
        found
    }

    /// The question to ask before Play. Each half gives the client's reason
    /// where the client has one, and names the server where only it does.
    pub fn prompt(&self) -> Option<PlayBuildPrompt> {
        let pending = self.pending();
        let scripts = self.roles.iter().find(|builds| builds.scripts.needs_rebuild());
        let native_plugins = self.roles.iter().find(|builds| builds.native_plugins.needs_rebuild());
        pending.any().then(|| PlayBuildPrompt {
            title: title_for(pending),
            reason: compose_reason(
                scripts.map(|builds| script_detail(builds.role, &builds.scripts)),
                native_plugins.map(|builds| native_plugin_detail(builds.role, &builds.native_plugins)),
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
/// itself with someone else's project. It names the server only when nothing of
/// the client's is stale.
fn title_for(pending: PendingPlayBuilds) -> &'static str {
    let client = pending.scripts.client || pending.native_plugins.client;
    match (client, pending.scripts.any(), pending.native_plugins.any()) {
        (true, true, true) => "Rebuild Scripts and Plugins",
        (true, false, true) => "Rebuild Plugins",
        (true, ..) => "Rebuild Scripts",
        (false, true, true) => "Rebuild Server Scripts and Plugins",
        (false, false, true) => "Rebuild Server Plugins",
        (false, ..) => "Rebuild Server Scripts",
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

/// The last build of `role`, named as the prompt speaks of it.
fn last_build(role: RuntimeRole) -> &'static str {
    match role {
        RuntimeRole::Client => "the last",
        RuntimeRole::Server => "the server's last",
    }
}

fn script_detail(role: RuntimeRole, state: &ScriptBuildState) -> String {
    match (state, role) {
        (ScriptBuildState::Stale { newest_source }, _) => format!(
            "{} changed after {} script build",
            source_label(newest_source),
            last_build(role)
        ),
        // `needs_rebuild` admits only Stale and NeverBuilt.
        (_, RuntimeRole::Client) => "the project's script sources have not been built yet".to_string(),
        (_, RuntimeRole::Server) => "the server's scripts have not been built yet".to_string(),
    }
}

fn native_plugin_detail(role: RuntimeRole, state: &NativePluginBuildState) -> String {
    let (image, native_plugin) = match role {
        RuntimeRole::Client => ("the project Play image", "native plugin"),
        RuntimeRole::Server => ("the server's Play image", "the server's native plugin"),
    };
    match state {
        NativePluginBuildState::Stale { plugin, newest_source } => format!(
            "{} changed after {} build of native plugin '{plugin}'",
            source_label(newest_source),
            last_build(role)
        ),
        NativePluginBuildState::NeverBuilt { plugin } if plugin == "project-play" => {
            format!("{image} has not been built")
        }
        NativePluginBuildState::InvalidImage { plugin, reason } if plugin == "project-play" => {
            format!("{image} needs rebuilding: {reason}")
        }
        NativePluginBuildState::NeverBuilt { plugin } => {
            format!("{native_plugin} '{plugin}' has not been built yet")
        }
        NativePluginBuildState::InvalidImage { plugin, reason } => {
            format!("{native_plugin} '{plugin}' needs rebuilding: {reason}")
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
