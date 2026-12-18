use acacia_asset::RuntimeRole;
use acacia_editor::host::{EditorHost, command_response};
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::{
    EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{RouteSpec, job_start_value},
};

use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildOrigin};

impl EditorServices {
    /// `Build.BuildPlayer`: the agent's direct `acacia build` call, which
    /// also builds headless players and needs no platform-build package. It
    /// starts the same player build job the Build window starts -- build
    /// preprocessors first, postprocessors when the job ends -- and answers
    /// at once with the job's id, so a long build holds up nothing else.
    pub(crate) fn build_player_route(
        &self,
        host: &EditorHost,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if self.session.borrow().project_path().is_empty() {
            return host.dispatch_spec(&mut self.session.borrow_mut(), spec, request);
        }
        let build = match requested_player_build(request) {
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

/// The player build a `Build.BuildPlayer` request names.
fn requested_player_build(request: &EditorHostRequest) -> Result<PlayerBuild, String> {
    let target = match request.arguments.get("target") {
        Some(EditorHostValue::String(target)) => target.as_str(),
        _ => std::env::consts::OS,
    };
    let target = acacia_engine_packages::platform_build_target(target)
        .ok_or_else(|| format!("Unknown build target '{target}'."))?;
    let profile = match request.arguments.get("profile") {
        Some(EditorHostValue::String(profile)) => match profile.as_str() {
            "dev" => "dev",
            "release" => "release",
            _ => return Err(format!("Unknown build profile '{profile}'.")),
        },
        _ => "dev",
    };
    let mut build = PlayerBuild::new(target, profile);
    build.origin = PlayerBuildOrigin::Direct;
    if let Some(EditorHostValue::String(path)) = request.arguments.get("outputPath") {
        build.output_path = Some(path.into());
    }
    if let Some(EditorHostValue::String(path)) = request.arguments.get("startupNodeAsset") {
        build.startup_node_asset = Some(path.clone());
    }
    if let Some(EditorHostValue::Bool(aot)) = request.arguments.get("aot") {
        build.aot = Some(*aot);
    }
    build.role = match request.arguments.get("role") {
        None => RuntimeRole::Client,
        Some(EditorHostValue::String(role)) => match role.as_str() {
            "client" => RuntimeRole::Client,
            "server" => RuntimeRole::Server,
            _ => return Err(format!("Unknown role '{role}'; expected 'client' or 'server'.")),
        },
        Some(_) => return Err("The role must be 'client' or 'server'.".into()),
    };
    Ok(build)
}
