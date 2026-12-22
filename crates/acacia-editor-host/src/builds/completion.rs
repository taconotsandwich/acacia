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
                BuildScriptsMessage::Done(completion) => completion,
            };
            let job_id = match &completion {
                BuildScriptsCompletion::Success { job_id, .. }
                | BuildScriptsCompletion::Failure { job_id, .. }
                | BuildScriptsCompletion::Cancelled { job_id } => *job_id,
            };
            if !self.owns(job_id, BuildKind::Scripts) {
                continue;
            }
            let cancelled = job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
            update.native_scripts_failed |= self.native_script_build
                && (cancelled || !matches!(&completion, BuildScriptsCompletion::Success { .. }));
            let event = match completion {
                BuildScriptsCompletion::Success { outcome, .. } if !cancelled => BuildEvent::ScriptsBuilt {
                    job_id,
                    outcome: *outcome,
                    native_changed: self.native_script_build,
                },
                completion => {
                    match completion {
                        BuildScriptsCompletion::Cancelled { .. } if !cancelled => {
                            session.cancel_job(job_id);
                            session.set_script_reload_state(ScriptReloadState::Idle);
                        }
                        BuildScriptsCompletion::Failure { error, .. } if !cancelled => {
                            let failed = session.apply_script_build_result(Err(*error));
                            let kind = failed.error_kind.unwrap_or(EditorCommandErrorKind::ExternalTool);
                            session.fail_job(job_id, kind, failed.message);
                        }
                        _ => {}
                    }
                    BuildEvent::Finished { job_id }
                }
            };
            self.finish(job_id);
            update.events.push(event);
            changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
        }
    }

    pub(super) fn drain_native_plugins(&mut self, session: &mut EditorSession, update: &mut BuildCompletions) {
        while let Ok(completion) = self.native_plugin_rx.try_recv() {
            let job_id = match &completion {
                NativePluginBuildCompletion::Success { job_id, .. }
                | NativePluginBuildCompletion::Failure { job_id, .. }
                | NativePluginBuildCompletion::Cancelled { job_id } => *job_id,
            };
            if !self.owns(job_id, BuildKind::NativePlugins) {
                continue;
            }
            let cancelled = job_status(session, job_id) == Some(EditorJobStatus::Cancelled);
            let mut succeeded = false;
            match completion {
                NativePluginBuildCompletion::Cancelled { .. } if !cancelled => {
                    session.cancel_job(job_id);
                }
                NativePluginBuildCompletion::Success { plugins, .. } if !cancelled => {
                    succeeded = true;
                    session.push_console_entry(ConsoleEntry::info(
                        format!("Build Plugins succeeded: {plugins} plugin(s) compiled."),
                        "build",
                    ));
                    session.complete_job(job_id, "Build Plugins complete.");
                }
                NativePluginBuildCompletion::Failure { error, .. } if !cancelled => {
                    let message = format!("Build Plugins failed: {error}");
                    session.push_console_entry(ConsoleEntry::error(message.clone(), "build"));
                    session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, message);
                }
                _ => {}
            }
            self.finish(job_id);
            update.events.push(if succeeded {
                BuildEvent::NativePluginsBuilt { job_id }
            } else {
                BuildEvent::Finished { job_id }
            });
            changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
        }
    }

    pub(super) fn drain_platform(&mut self, session: &mut EditorSession, update: &mut BuildCompletions) {
        const MAX_BUILD_LINES_PER_TICK: usize = 512;
        let mut line_count = 0;
        while line_count < MAX_BUILD_LINES_PER_TICK {
            let Ok(message) = self.platform_rx.try_recv() else {
                break;
            };
            if matches!(&message, PlatformBuildMessage::Line { .. }) {
                line_count += 1;
            }
            self.apply_platform_message(session, update, message);
        }
    }

    pub(super) fn apply_platform_message(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
        message: PlatformBuildMessage,
    ) {
        match message {
            PlatformBuildMessage::Started { job_id } => {
                if self.owns(job_id, BuildKind::Platform)
                    && job_status(session, job_id) == Some(EditorJobStatus::Running)
                {
                    session.update_job_progress(job_id, 0, "Building player.");
                    changed(update, &[EditorRefreshHint::Jobs]);
                }
            }
            PlatformBuildMessage::Line { job_id, line } => {
                if self.owns(job_id, BuildKind::Platform)
                    && job_status(session, job_id) == Some(EditorJobStatus::Running)
                {
                    session.push_console_entry(ConsoleEntry::info(line, "build"));
                    changed(update, &[EditorRefreshHint::Console]);
                }
            }
            PlatformBuildMessage::Done { job_id, result } => {
                if !self.owns(job_id, BuildKind::Platform) {
                    return;
                }
                let (ended, message) = match result {
                    _ if job_status(session, job_id) == Some(EditorJobStatus::Cancelled) => {
                        (BuildResultKind::Cancelled, String::new())
                    }
                    Err(project::PlatformBuildError::Cancelled) => (BuildResultKind::Cancelled, String::new()),
                    Ok(summary) => (
                        BuildResultKind::Succeeded,
                        format!("Build succeeded: {}.", summary.label),
                    ),
                    Err(error) => (BuildResultKind::Failed, error.to_string()),
                };
                let player = self.player.take_if(|(id, _, _)| *id == job_id);
                let report = player.map(|(_, build, started)| PlayerBuildReport {
                    build,
                    result: ended,
                    duration: started.elapsed(),
                    errors: match ended {
                        BuildResultKind::Failed => vec![message.clone()],
                        _ => Vec::new(),
                    },
                });
                match ended {
                    BuildResultKind::Succeeded => {
                        session.push_console_entry(ConsoleEntry::info(message.clone(), "build"));
                        let result = serde_json::json!(report.clone().map(BuildReport::from));
                        session.complete_job_with_result(job_id, message, result);
                    }
                    BuildResultKind::Cancelled => {
                        session.cancel_job(job_id);
                    }
                    BuildResultKind::Failed => {
                        session.push_console_entry(ConsoleEntry::error(message.clone(), "build"));
                        session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, message);
                    }
                }
                self.player_builds.extend(report.map(|report| (Some(job_id), report)));
                self.finish(job_id);
                update.events.push(BuildEvent::Finished { job_id });
                changed(update, &[EditorRefreshHint::Jobs, EditorRefreshHint::Console]);
            }
        }
    }
}
