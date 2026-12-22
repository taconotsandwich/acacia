use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildOrigin, PlayerBuildReport};
use crate::live_routes::{RequestOutcome, RouteCaller};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    build::{BuildOptions, BuildReport, BuildRequest, BuildResultKind, BuildSelection},
    routes::RouteArgumentError,
};
use std::{cell::Cell, time::Duration};

/// The one build request in flight, held until it ends.
pub(super) struct BuildClaim<'a>(&'a Cell<bool>);
impl Drop for BuildClaim<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl EditorServices {
    /// Claim the slot of a build or another Project route in a worker process,
    /// or `None` while another request holds it, the build lease is taken, or a
    /// build's events are still to be delivered.
    pub(super) fn claim_player_build(&self) -> Option<BuildClaim<'_>> {
        if self.build_request.get() || self.background.is_building() || self.editor_events.build_pending() {
            return None;
        }
        self.build_request.set(true);
        Some(BuildClaim(&self.build_request))
    }

    /// Code may ask to wait for the build here, which holds the session thread
    /// until it ends. A run's step waits for the build's job instead, so the
    /// thread goes on and the run can be cancelled.
    pub(crate) fn build_pipeline_route(&self, request: BuildRequest, caller: RouteCaller) -> RequestOutcome {
        if caller == RouteCaller::Code && request.options.wait_for_completion {
            return self.build_pipeline_build(request).into();
        }
        let refuse = |kind, message: String| {
            self.session.borrow_mut().presentation_mut().build.error = message.clone();
            let mut response = EditorHostResponse::error(kind, message);
            response.refresh_hints = ["Project", "Jobs", "Console"].map(str::to_owned).to_vec();
            RequestOutcome::from(response)
        };
        let (build, run_after_build) = match self.prepare_build_request(request, false) {
            Ok(prepared) => prepared,
            Err((kind, message)) => return refuse(kind, message),
        };
        let Some(_claim) = self.claim_player_build() else {
            return refuse(
                EditorHostErrorKind::State,
                "Another build request is already running.".into(),
            );
        };
        let start =
            self.background
                .start_player_build_for(&self.session, &self.editor_events, Some(build), run_after_build);
        self.deliver_pending_editor_events();
        RequestOutcome::began(start.result, start.job_id)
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

    fn prepare_build_request(
        &self,
        request: BuildRequest,
        require_wait: bool,
    ) -> Result<(PlayerBuild, bool), (EditorHostErrorKind, String)> {
        if self.project_root().is_none() {
            return Err((EditorHostErrorKind::State, "No project is open.".into()));
        }
        if self.shut_down.get() {
            return Err((EditorHostErrorKind::State, "The editor has shut down.".into()));
        }
        let BuildOptions {
            run_after_build,
            wait_for_completion,
            ..
        } = request.options;
        let build = resolve_build(request).map_err(invalid)?;
        if require_wait && !wait_for_completion {
            return Err(invalid(
                "Build requires waitForCompletion=true to return a final BuildReport.",
            ));
        }
        if run_after_build && !build.target.run_supported {
            return Err(invalid("This build target does not support running after the build."));
        }
        Ok((build, run_after_build))
    }

    fn execute_build_request(&self, request: BuildRequest) -> Result<BuildReport, (EditorHostErrorKind, String)> {
        let (build, run_after_build) = self.prepare_build_request(request, true)?;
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
        let report = match start.job_id {
            Some(job_id) => {
                // The wait below holds the session thread, so the Tasks panel and
                // other threads need the build's job before it.
                crate::agentic::jobs::run_of_session_job(self, job_id);
                self.session.borrow_mut().publish_snapshot();
                let report = self
                    .background
                    .wait_player_build(&self.session, job_id)
                    .map_err(|error| (EditorHostErrorKind::State, error))?;
                self.postprocess_player_build(report.clone());
                self.deliver_pending_editor_events();
                report
            }
            None => PlayerBuildReport::without_worker(
                build,
                BuildResultKind::Failed,
                Duration::ZERO,
                vec![start.result.message],
            ),
        };
        Ok(report.report)
    }
}

fn invalid(message: impl Into<String>) -> (EditorHostErrorKind, String) {
    (EditorHostErrorKind::InvalidArguments, message.into())
}

/// The player build `request` asks for. A supplied profile has the name of its
/// target's platform profile.
fn resolve_build(request: BuildRequest) -> Result<PlayerBuild, String> {
    let name = match &request.selection {
        BuildSelection::Id(_) => None,
        BuildSelection::Profile(profile) => Some(profile.name.clone()),
    };
    let direct = request.direct().map_err(|error| error.to_string())?;
    let build = PlayerBuild::direct(direct)?;
    if name.is_some_and(|name| name != build.target.label) {
        return Err(RouteArgumentError::BuildProfileOverride.to_string());
    }
    Ok(PlayerBuild {
        origin: PlayerBuildOrigin::Pipeline,
        ..build
    })
}

#[cfg(test)]
#[path = "../tests/editor_services/build_profiles.rs"]
mod tests;
