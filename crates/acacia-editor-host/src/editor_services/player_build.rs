use acacia_asset::RuntimeRole;
use acacia_editor::host::command_response;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostResponse,
    build::{DirectBuildRequest, PlayerBuildCall},
    routes::job_start_value,
};

use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildOrigin};

impl EditorServices {
    /// `Build.BuildPlayer`: handles both direct player build arguments
    /// (which need no platform-build package and return a job id) and
    /// pipeline build requests (`id` or `profile` object with optional
    /// `options`).
    pub(crate) fn build_player_route(&self, call: PlayerBuildCall) -> EditorHostResponse {
        match call {
            PlayerBuildCall::Pipeline(request) => self.build_pipeline_route(request),
            PlayerBuildCall::Direct(direct) => self.start_direct_player_build(direct),
        }
    }

    fn start_direct_player_build(&self, direct: DirectBuildRequest) -> EditorHostResponse {
        if self.session.borrow().project_path().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        let build = match direct_player_build(direct) {
            Ok(build) => build,
            Err(message) => {
                return self.refuse_player_build(message, EditorCommandErrorKind::Validation);
            }
        };
        let start = self
            .background
            .start_player_build_for(&self.session, &self.editor_events, Some(build), false);
        self.deliver_pending_editor_events();
        let value = job_start_value(start.job_id.map(EditorJobId::value), start.result.message.clone());
        command_response(start.result, Some(value))
    }

    fn refuse_player_build(&self, message: String, kind: EditorCommandErrorKind) -> EditorHostResponse {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(message.clone(), "build"));
        command_response(
            EditorCommandResult::failed(message, "build", kind, vec![EditorRefreshHint::Console]),
            None,
        )
    }
}

fn direct_player_build(direct: DirectBuildRequest) -> Result<PlayerBuild, String> {
    let target = direct.target.as_deref().unwrap_or(std::env::consts::OS);
    let target = acacia_engine_packages::platform_build_target(target)
        .ok_or_else(|| format!("Unknown build target '{target}'."))?;
    let profile = match direct.profile.as_deref() {
        None | Some("dev") => "dev",
        Some("release") => "release",
        Some(other) => return Err(format!("Unknown build profile '{other}'.")),
    };
    let mut build = PlayerBuild::new(target, profile);
    build.origin = PlayerBuildOrigin::Direct;
    build.output_path = direct.output_path.map(Into::into);
    build.startup_node_asset = direct.startup_node_asset;
    build.aot = direct.aot;
    build.role = match direct.role.as_deref() {
        None | Some("client") => RuntimeRole::Client,
        Some("server") => RuntimeRole::Server,
        Some(other) => return Err(format!("Unknown role '{other}'; expected 'client' or 'server'.")),
    };
    Ok(build)
}
