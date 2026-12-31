use super::*;

impl BuildService {
    pub(super) fn drain_scripts(&mut self, session: &mut EditorSession, update: &mut BuildCompletions) {
        while let Ok(message) = self.script_rx.try_recv() {
            let completion = match message {
                BuildScriptsMessage::Stage { job_id, stage } => {
                    if self.owns(job_id, BuildKind::Scripts)
                        && job_status(session, job_id) == Some(EditorJobStatus::Running)
                    {
                        session.update_job_progress(job_id, 0, stage);
                        changed(update, &[EditorRefreshHint::Jobs]);
                    }
                    continue;
                }
                // Shown whatever the build's end: the build reports it once.
                BuildScriptsMessage::Warning { job_id, warning } => {
                    if self.owns(job_id, BuildKind::Scripts) {
                        session.push_console_entry(ConsoleEntry::warn(warning, "scripting"));
                        changed(update, &[EditorRefreshHint::Console]);
                    }
                    continue;
                }
                BuildScriptsMessage::Done(completion) => *completion,
            };
            let BuildScriptsCompletion {
                job_id,
                mut built,
                mut failure,
            } = completion;
            if !self.owns(job_id, BuildKind::Scripts) {
                continue;
            }
            let cancelled = job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
            if cancelled {
                failure = Some(Box::new(EditorProjectError::BuildCancelled));
            }
            if failure.is_some() && !self.keeps_client_half() {
                built.client = None;
            }
            update.native_scripts_failed |= self.native_script_build && failure.is_some();
            update.events.push(match failure {
                Some(error) if built.client.is_none() => {
                    match *error {
                        EditorProjectError::BuildCancelled if cancelled => {}
                        EditorProjectError::BuildCancelled => {
                            session.cancel_job(job_id);
                            if self.active.as_ref().is_some_and(|active| active.roles.client) {
                                session.set_script_reload_state(ScriptReloadState::Idle);
                            }
                        }
                        error => {
                            let failed = session.apply_script_build_result(Err(error));
                            let kind = failed.error_kind.unwrap_or(EditorCommandErrorKind::ExternalTool);
                            session.fail_job(job_id, kind, failed.message);
                        }
                    }
                    BuildEvent::Finished { job_id }
                }
                failure => BuildEvent::ScriptsBuilt {
                    job_id,
                    built,
                    failure,
                    native_changed: self.native_script_build,
                },
            });
            self.finish(job_id);
            changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
        }
    }

    pub(super) fn drain_native_plugins(&mut self, session: &mut EditorSession, update: &mut BuildCompletions) {
        while let Ok(completion) = self.native_plugin_rx.try_recv() {
            let NativePluginBuildCompletion {
                job_id,
                client_built,
                result,
            } = completion;
            if !self.owns(job_id, BuildKind::NativePlugins) {
                continue;
            }
            let cancelled = job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
            let mut succeeded = false;
            match result {
                Err(NativePluginBuildFailure::Cancelled) if !cancelled => {
                    session.cancel_job(job_id);
                }
                Ok(plugins) if !cancelled => {
                    succeeded = true;
                    session.push_console_entry(ConsoleEntry::info(
                        format!("Build Plugins succeeded: {plugins} plugin(s) compiled."),
                        "build",
                    ));
                    session.complete_job(job_id, "Build Plugins complete.");
                }
                Err(NativePluginBuildFailure::Message(error)) if !cancelled => {
                    let message = format!("Build Plugins failed: {error}");
                    session.push_console_entry(ConsoleEntry::error(message.clone(), "build"));
                    session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, message);
                }
                _ => {}
            }
            update.client_plugins_built |= client_built && (succeeded || self.keeps_client_half());
            self.finish(job_id);
            update.events.push(if succeeded {
                BuildEvent::NativePluginsBuilt { job_id }
            } else {
                BuildEvent::Finished { job_id }
            });
            changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
        }
    }

    pub(super) fn drain_routes(&mut self, session: &mut EditorSession, update: &mut BuildCompletions) {
        const MAX_LINES_PER_TICK: usize = 512;
        let mut line_count = 0;
        while line_count < MAX_LINES_PER_TICK {
            let Ok(message) = self.route_rx.try_recv() else {
                break;
            };
            if matches!(&message, RouteMessage::Line { .. }) {
                line_count += 1;
            }
            self.apply_route_message(session, update, message);
        }
    }

    pub(super) fn apply_route_message(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
        message: RouteMessage,
    ) {
        let job_id = match &message {
            RouteMessage::Started { job_id }
            | RouteMessage::Line { job_id, .. }
            | RouteMessage::Done { job_id, .. } => *job_id,
        };
        let Some(spec) = self.route_of(job_id) else {
            return;
        };
        let status = job_status(session, job_id);
        let running = status == Some(EditorJobStatus::Running);
        match message {
            RouteMessage::Started { .. } if running => {
                session.update_job_progress(job_id, 0, running_message(spec));
                changed(update, &[EditorRefreshHint::Jobs]);
            }
            RouteMessage::Line { line, .. } if running => {
                session.push_console_entry(ConsoleEntry::info(line, route_category(spec)));
                changed(update, &[EditorRefreshHint::Console]);
            }
            RouteMessage::Started { .. } | RouteMessage::Line { .. } => {}
            RouteMessage::Done { result, .. } => {
                let result = match status {
                    Some(EditorJobStatus::Cancelled) => Err(RouteWorkerError::Cancelled),
                    _ => result,
                };
                self.end_route(session, update, job_id, spec, result);
                self.finish(job_id);
                update.events.push(BuildEvent::RouteEnded { job_id });
                changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
            }
        }
    }

    /// The route the worker process of `job_id` does, while it holds the lease.
    fn route_of(&self, job_id: EditorJobId) -> Option<&'static RouteSpec> {
        let active = self.active.as_ref().filter(|active| active.job_id == job_id)?;
        active.route.as_ref().map(|route| route.spec)
    }

    /// End the job of a route with what its worker made, and keep the report of
    /// a player build for its postprocessors.
    fn end_route(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
        job_id: EditorJobId,
        spec: &'static RouteSpec,
        result: Result<Value, RouteWorkerError>,
    ) {
        let player = self.player.take_if(|(id, _, _)| *id == job_id);
        let (ended, errors, value) = match &result {
            Ok(value) => (BuildResultKind::Succeeded, Vec::new(), Some(value)),
            Err(RouteWorkerError::Cancelled) => (BuildResultKind::Cancelled, Vec::new(), None),
            Err(RouteWorkerError::RouteFailed { message, value }) => {
                (BuildResultKind::Failed, vec![message.clone()], value.as_ref())
            }
            Err(error) => (BuildResultKind::Failed, vec![error.to_string()], None),
        };
        let report = player.map(|(_, build, started)| {
            match value.and_then(|value| serde_json::from_value::<BuildReport>(value.clone()).ok()) {
                Some(report) => PlayerBuildReport { build, report },
                None => PlayerBuildReport::without_worker(build, ended, started.elapsed(), errors),
            }
        });
        let category = route_category(spec);
        match result {
            Ok(value) => {
                let message = match &report {
                    Some(PlayerBuildReport { build, .. }) => {
                        format!("Build succeeded: {} ({}).", build.target.token, build.profile)
                    }
                    None => format!("Completed {}.", spec.api),
                };
                let value = report.as_ref().map_or(value, |report| json!(report.report));
                session.push_console_entry(ConsoleEntry::info(message.clone(), category));
                session.complete_job_with_result(job_id, message, value);
                if spec.refresh.contains(&RefreshTarget::Assets) {
                    let refreshed = session.refresh_assets();
                    changed(update, &refreshed.refresh_hints);
                }
            }
            Err(RouteWorkerError::Cancelled) => {
                session.cancel_job(job_id);
            }
            Err(error) => {
                let message = error.to_string();
                session.push_console_entry(ConsoleEntry::error(message.clone(), category));
                match error {
                    RouteWorkerError::RouteFailed { value: Some(value), .. } => {
                        session.fail_job_with_result(job_id, EditorCommandErrorKind::ExternalTool, message, value)
                    }
                    _ => session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, message),
                };
            }
        }
        self.player_builds.extend(report.map(|report| (Some(job_id), report)));
    }
}
