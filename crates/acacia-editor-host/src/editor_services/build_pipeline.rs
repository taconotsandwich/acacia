use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildReport};
use acacia_asset::RuntimeRole;
use acacia_editor::{host::command_response, project::PlayerBuildOptions, session::EditorJobId};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    build::{
        BuildConfiguration, BuildProfile, BuildProfileId, BuildReport, BuildRequest, BuildResultKind, BuildSelection,
        BuildTarget,
    },
    routes::job_start_value,
};
use std::{cell::Cell, time::Duration};

/// The one player build in flight, held until it ends.
pub(super) struct BuildClaim<'a>(&'a Cell<bool>);
impl Drop for BuildClaim<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl EditorServices {
    /// Claim the player build slot, or `None` while another build request
    /// runs, a background build runs, or a build's events are still to be
    /// delivered.
    pub(super) fn claim_player_build(&self) -> Option<BuildClaim<'_>> {
        if self.build_request.get() || self.background.is_building() || self.editor_events.build_pending() {
            return None;
        }
        self.build_request.set(true);
        Some(BuildClaim(&self.build_request))
    }

    pub(crate) fn build_pipeline_route(&self, request: BuildRequest) -> EditorHostResponse {
        if request.options.wait_for_completion {
            return self.build_pipeline_build(request);
        }
        let (build, _profile, run_after_build) = match self.prepare_build_request(request, false) {
            Ok(prepared) => prepared,
            Err((kind, message)) => {
                self.session.borrow_mut().presentation_mut().build.error = message.clone();
                let mut response = EditorHostResponse::error(kind, message);
                response.refresh_hints = ["Project", "Jobs", "Console"].map(str::to_owned).to_vec();
                return response;
            }
        };
        let Some(_claim) = self.claim_player_build() else {
            let message = "Another build request is already running.".to_owned();
            self.session.borrow_mut().presentation_mut().build.error = message.clone();
            let mut response = EditorHostResponse::error(EditorHostErrorKind::State, message);
            response.refresh_hints = ["Project", "Jobs", "Console"].map(str::to_owned).to_vec();
            return response;
        };
        let start =
            self.background
                .start_player_build_for(&self.session, &self.editor_events, Some(build), run_after_build);
        self.deliver_pending_editor_events();
        let value = job_start_value(start.job_id.map(EditorJobId::value), start.result.message.clone());
        command_response(start.result, Some(value))
    }

    pub(crate) fn build_pipeline_build(&self, request: BuildRequest) -> EditorHostResponse {
        let result = self.execute_build_request(request);
        let mut response = match result {
            Ok(report) => match serde_json::to_value(report) {
                Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
            },
            Err((kind, message)) => EditorHostResponse::error(kind, message),
        };
        response.refresh_hints = ["Project", "Jobs", "Console"].map(str::to_owned).to_vec();
        response
    }

    pub(crate) fn build_pipeline_clean(&self, id: BuildProfileId) -> EditorHostResponse {
        let mut response = match self.clean_build_products(id) {
            Ok(()) => EditorHostResponse::success(None),
            Err((kind, message)) => EditorHostResponse::error(kind, message),
        };
        response.refresh_hints = ["Project", "Console"].map(str::to_owned).to_vec();
        response
    }

    /// Remove the products and caches of the profile `id` names, while no
    /// build runs.
    fn clean_build_products(&self, id: BuildProfileId) -> Result<(), (EditorHostErrorKind, String)> {
        let Some(root) = self.project_root() else {
            return Err((EditorHostErrorKind::State, "No project is open.".into()));
        };
        if self.shut_down.get() {
            return Err((EditorHostErrorKind::State, "The editor has shut down.".into()));
        }
        let (build, _) = resolve_profile(BuildSelection::Id(id)).map_err(invalid)?;
        let Some(_claim) = self.claim_player_build() else {
            return Err((
                EditorHostErrorKind::State,
                "A build is running; clean after it ends.".into(),
            ));
        };
        let options = PlayerBuildOptions {
            profile: build.profile.to_owned(),
            target: Some(build.target.token.to_owned()),
            role: build.role,
            ..PlayerBuildOptions::default()
        };
        acacia_editor::project::clean_project_player(&root.to_string_lossy(), &options)
            .map_err(|error| (EditorHostErrorKind::State, error.to_string()))
    }

    fn prepare_build_request(
        &self,
        request: BuildRequest,
        require_wait: bool,
    ) -> Result<(PlayerBuild, BuildProfile, bool), (EditorHostErrorKind, String)> {
        if self.project_root().is_none() {
            return Err((EditorHostErrorKind::State, "No project is open.".into()));
        }
        if self.shut_down.get() {
            return Err((EditorHostErrorKind::State, "The editor has shut down.".into()));
        }
        let (build, profile) = resolve_profile(request.selection).map_err(invalid)?;
        if request.options.clean {
            return Err(invalid("Clean builds are not supported by this build service."));
        }
        if require_wait && !request.options.wait_for_completion {
            return Err(invalid(
                "Build requires waitForCompletion=true to return a final BuildReport.",
            ));
        }
        if request.options.run_after_build && !build.target.run_supported {
            return Err(invalid("This build target does not support running after the build."));
        }
        if request.options.run_after_build
            && (build.output_path.is_some() || build.startup_node_asset.is_some() || build.aot.is_some())
        {
            return Err(invalid(
                "Run does not accept player profile overrides; build the profile separately.",
            ));
        }
        Ok((build, profile, request.options.run_after_build))
    }

    fn execute_build_request(&self, request: BuildRequest) -> Result<BuildReport, (EditorHostErrorKind, String)> {
        let (build, profile, run_after_build) = self.prepare_build_request(request, true)?;
        let Some(_claim) = self.claim_player_build() else {
            return Err((
                EditorHostErrorKind::State,
                "Another build request is already running.".into(),
            ));
        };
        let start = self.background.start_player_build_for(
            &self.session,
            &self.editor_events,
            Some(build.clone()),
            run_after_build,
        );
        self.deliver_pending_editor_events();
        // The wait below holds the session thread, so the Tasks panel and other
        // threads need the build's job before it.
        if crate::agentic::jobs::adopt_session_jobs(self) {
            self.session.borrow_mut().publish_snapshot();
        }
        let report = match start.job_id {
            Some(job_id) => {
                let report = self
                    .background
                    .wait_player_build(&self.session, job_id)
                    .map_err(|error| (EditorHostErrorKind::State, error))?;
                self.postprocess_player_build(report.clone());
                self.deliver_pending_editor_events();
                report
            }
            None => PlayerBuildReport {
                build,
                result: BuildResultKind::Failed,
                duration: Duration::ZERO,
                errors: vec![start.result.message],
            },
        };
        Ok(BuildReport {
            profile: profile.id,
            result: report.result,
            output_path: profile.output_path,
            executable_path: None,
            duration: report.duration,
            warnings: Vec::new(),
            errors: report.errors,
            stages: Vec::new(),
            bundle_size: None,
        })
    }
}

fn invalid(message: impl Into<String>) -> (EditorHostErrorKind, String) {
    (EditorHostErrorKind::InvalidArguments, message.into())
}

/// The player build a selection names. A supplied profile may override the
/// output path, startup node and AOT choice of its target's platform
/// profile; its id, name and development flag must match that profile.
fn resolve_profile(selection: BuildSelection) -> Result<(PlayerBuild, BuildProfile), String> {
    let (token, configuration, role, supplied) = match selection {
        BuildSelection::Id(id) => {
            let (id, role) = match id.0.strip_suffix("-server") {
                Some(client_id) => (client_id, RuntimeRole::Server),
                None => (id.0.as_str(), RuntimeRole::Client),
            };
            let (token, configuration) = if let Some(token) = id.strip_suffix("-dev") {
                (token.to_owned(), BuildConfiguration::Debug)
            } else if let Some(token) = id.strip_suffix("-release") {
                (token.to_owned(), BuildConfiguration::Release)
            } else {
                return Err("Build profile ids must end in -dev or -release.".into());
            };
            (token, configuration, role, None)
        }
        BuildSelection::Profile(profile) => (
            profile.target.token().to_owned(),
            profile.configuration,
            profile.role,
            Some(profile),
        ),
    };
    let target = acacia_engine_packages::platform_build_target(&token)
        .ok_or_else(|| format!("Unknown build target '{token}'."))?;
    let kind = BuildTarget::from_token(&token).ok_or_else(|| format!("Unknown build target '{token}'."))?;
    let platform = BuildProfile::platform(kind, configuration, role, target.label.to_owned());
    let mut build = PlayerBuild::new(target, configuration.profile());
    build.role = role;
    let Some(profile) = supplied else {
        return Ok((build, platform));
    };
    let overridden = BuildProfile {
        output_path: profile.output_path.clone(),
        startup_node_asset: profile.startup_node_asset.clone(),
        aot: profile.aot,
        ..platform
    };
    if profile != overridden {
        return Err("A build profile may override only the output path, startup node and AOT choice of its target's platform profile.".into());
    }
    build.output_path = (!profile.output_path.is_empty()).then(|| profile.output_path.clone().into());
    build.startup_node_asset = (!profile.startup_node_asset.is_empty()).then(|| profile.startup_node_asset.clone());
    build.aot = profile.aot;
    Ok((build, profile))
}

#[cfg(test)]
#[path = "../tests/editor_services/build_profiles.rs"]
mod tests;
