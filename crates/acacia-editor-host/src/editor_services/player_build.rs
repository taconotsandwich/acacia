use acacia_editor::host::{command_response, EditorHost};
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::{
    routes::RouteSpec, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildReport, PlayerBuildResult};

impl EditorServices {
    /// `Build.BuildPlayer`: the agent's direct `acacia build` call, which
    /// also builds headless players, needs no platform-build package, and
    /// answers with the CLI's output line. It runs the same build processor
    /// lifecycle as `BuildPipeline.Build` and holds the same build slot.
    pub(crate) fn build_player_route(
        &self,
        host: &EditorHost,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        if self.session.borrow().project_path().is_empty() {
            return host.dispatch_spec(&mut self.session.borrow_mut(), spec, request);
        }
        let Some(_claim) = self.claim_player_build() else {
            return self.refuse_player_build(
                "A build is already running.".into(),
                EditorCommandErrorKind::State,
            );
        };
        let target = match request.arguments.get("target") {
            Some(EditorHostValue::String(target)) => target.as_str(),
            _ => std::env::consts::OS,
        };
        let Some(target) = acacia_engine_packages::platform_build_target(target) else {
            return self.refuse_player_build(
                format!("Unknown build target '{target}'."),
                EditorCommandErrorKind::Validation,
            );
        };
        let profile = match request.arguments.get("profile") {
            Some(EditorHostValue::String(profile)) => match profile.as_str() {
                "dev" => "dev",
                "release" => "release",
                _ => {
                    return self.refuse_player_build(
                        format!("Unknown build profile '{profile}'."),
                        EditorCommandErrorKind::Validation,
                    );
                }
            },
            _ => "dev",
        };
        let mut build = PlayerBuild::new(target, profile);
        if let Some(EditorHostValue::String(path)) = request.arguments.get("outputPath") {
            build.output_path = Some(path.into());
        }
        if let Some(EditorHostValue::String(path)) = request.arguments.get("startupNodeAsset") {
            build.startup_node_asset = Some(path.clone());
        }
        if let Some(EditorHostValue::Bool(aot)) = request.arguments.get("aot") {
            build.aot = Some(*aot);
        }
        if let Err(error) = self.editor_events.preprocess_build(&build) {
            return self.refuse_player_build(error, EditorCommandErrorKind::Validation);
        }
        self.editor_events.build_started(build.clone());
        let started = std::time::Instant::now();
        let response = host.dispatch_spec(&mut self.session.borrow_mut(), spec, request);
        let errors: Vec<String> = response
            .error
            .as_ref()
            .map(|error| error.message.clone())
            .into_iter()
            .collect();
        self.postprocess_player_build(PlayerBuildReport {
            build,
            result: if response.is_success() {
                PlayerBuildResult::Succeeded
            } else {
                PlayerBuildResult::Failed
            },
            duration: started.elapsed(),
            errors,
        });
        response
    }

    fn refuse_player_build(
        &self,
        message: String,
        kind: EditorCommandErrorKind,
    ) -> EditorHostResponse {
        self.session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::error(message.clone(), "build"));
        command_response(
            EditorCommandResult::failed(message, "build", kind, vec![EditorRefreshHint::Console]),
            None,
        )
    }
}
