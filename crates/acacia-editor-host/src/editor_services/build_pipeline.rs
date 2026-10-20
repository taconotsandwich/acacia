use super::EditorServices;
use crate::builds::{PlayerBuild, PlayerBuildReport, PlayerBuildResult};
use acacia_editor_protocol::{
    build::{
        BuildConfiguration, BuildProfile, BuildReport, BuildRequest, BuildResultKind,
        BuildSelection, BuildTarget,
    },
    EditorHostErrorKind, EditorHostResponse, EditorHostValue,
};
use std::{cell::Cell, time::Duration};

struct RequestScope<'a>(&'a Cell<bool>);
impl Drop for RequestScope<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl EditorServices {
    pub(crate) fn build_pipeline_build(&self, request: BuildRequest) -> EditorHostResponse {
        let result = self.execute_build_request(request);
        let mut response = match result {
            Ok(report) => match serde_json::to_value(report) {
                Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
                Err(error) => {
                    EditorHostResponse::error(EditorHostErrorKind::State, error.to_string())
                }
            },
            Err((kind, message)) => EditorHostResponse::error(kind, message),
        };
        response.refresh_hints = ["Project", "Jobs", "Console"].map(str::to_owned).to_vec();
        response
    }

    fn execute_build_request(
        &self,
        request: BuildRequest,
    ) -> Result<BuildReport, (EditorHostErrorKind, String)> {
        if self.project_root().is_none() {
            return Err((EditorHostErrorKind::State, "No project is open.".into()));
        }
        if self.shut_down.get() {
            return Err((
                EditorHostErrorKind::State,
                "The editor has shut down.".into(),
            ));
        }
        let (build, profile) = resolve_profile(request.selection).map_err(invalid)?;
        if request.options.clean {
            return Err(invalid(
                "Clean builds are not supported by this build service.",
            ));
        }
        if !request.options.wait_for_completion {
            return Err(invalid(
                "Build requires waitForCompletion=true to return a final BuildReport.",
            ));
        }
        if request.options.run_after_build && !build.target.run_supported {
            return Err(invalid(
                "This build target does not support running after the build.",
            ));
        }
        if self.build_request.get() || self.background.is_building() {
            return Err((
                EditorHostErrorKind::State,
                "Another build request is already running.".into(),
            ));
        }
        self.build_request.set(true);
        let _request = RequestScope(&self.build_request);
        let start = self.background.start_player_build_for(
            &self.session,
            &self.editor_events,
            Some(build),
            request.options.run_after_build,
        );
        self.deliver_editor_events();
        let report = match start.job_id {
            Some(job_id) => {
                let report = self
                    .background
                    .wait_player_build(&self.session, job_id)
                    .map_err(|error| (EditorHostErrorKind::State, error))?;
                self.postprocess_player_build(report.clone());
                self.deliver_editor_events();
                report
            }
            None => PlayerBuildReport {
                build,
                result: PlayerBuildResult::Failed,
                duration: Duration::ZERO,
                errors: vec![start.result.message],
            },
        };
        Ok(BuildReport {
            profile: profile.id,
            result: match report.result {
                PlayerBuildResult::Succeeded => BuildResultKind::Succeeded,
                PlayerBuildResult::Failed => BuildResultKind::Failed,
                PlayerBuildResult::Cancelled => BuildResultKind::Cancelled,
            },
            output_path: String::new(),
            duration: report.duration,
            warnings: Vec::new(),
            errors: report.errors,
        })
    }
}

fn invalid(message: impl Into<String>) -> (EditorHostErrorKind, String) {
    (EditorHostErrorKind::InvalidArguments, message.into())
}

fn resolve_profile(selection: BuildSelection) -> Result<(PlayerBuild, BuildProfile), String> {
    let (token, configuration, supplied) = match selection {
        BuildSelection::Id(id) => {
            let (token, configuration) = if let Some(token) = id.0.strip_suffix("-dev") {
                (token.to_owned(), BuildConfiguration::Debug)
            } else if let Some(token) = id.0.strip_suffix("-release") {
                (token.to_owned(), BuildConfiguration::Release)
            } else {
                return Err("Build profile ids must end in -dev or -release.".into());
            };
            (token, configuration, None)
        }
        BuildSelection::Profile(profile) => (
            profile.target.token().to_owned(),
            profile.configuration,
            Some(profile),
        ),
    };
    let target = acacia_engine_packages::platform_build_target(&token)
        .ok_or_else(|| format!("Unknown build target '{token}'."))?;
    let kind = BuildTarget::from_token(&token)
        .ok_or_else(|| format!("Unknown build target '{token}'."))?;
    let profile = BuildProfile::platform(kind, configuration, target.label.to_owned());
    if supplied
        .as_ref()
        .is_some_and(|supplied| *supplied != profile)
    {
        return Err("This build service supports canonical platform profiles without output, startup, AOT, development, name or id overrides.".into());
    }
    Ok((
        PlayerBuild {
            target,
            profile: configuration.profile(),
        },
        profile,
    ))
}
