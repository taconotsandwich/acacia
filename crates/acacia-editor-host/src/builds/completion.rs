use super::*;

impl BuildService {
    pub(super) fn drain_scripts(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
    ) {
        while let Ok(completion) = self.script_rx.try_recv() {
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
                BuildScriptsCompletion::Success { outcome, .. } if !cancelled => {
                    BuildEvent::ScriptsBuilt {
                        job_id,
                        outcome: *outcome,
                        native_changed: self.native_script_build,
                    }
                }
                completion => {
                    match completion {
                        BuildScriptsCompletion::Cancelled { .. } if !cancelled => {
                            session.cancel_job(job_id);
                            session.set_script_reload_state(ScriptReloadState::Idle);
                        }
                        BuildScriptsCompletion::Failure { error, .. } if !cancelled => {
                            let kind = session
                                .apply_script_build_result(Err(*error))
                                .error_kind
                                .unwrap_or(EditorCommandErrorKind::ExternalTool);
                            session.fail_job(job_id, kind, "Script build failed.");
                        }
                        _ => {}
                    }
                    BuildEvent::Finished { job_id }
                }
            };
            self.finish(job_id);
            update.events.push(event);
            changed(
                update,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        }
    }

    pub(super) fn drain_native_plugins(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
    ) {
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
                    session.push_console_entry(ConsoleEntry::error(
                        format!("Build Plugins failed: {error}"),
                        "build",
                    ));
                    session.fail_job(
                        job_id,
                        EditorCommandErrorKind::ExternalTool,
                        "Build Plugins failed.",
                    );
                }
                _ => {}
            }
            self.finish(job_id);
            update.events.push(if succeeded {
                BuildEvent::NativePluginsBuilt { job_id }
            } else {
                BuildEvent::Finished { job_id }
            });
            changed(
                update,
                &[EditorRefreshHint::Jobs, EditorRefreshHint::Console],
            );
        }
    }

    pub(super) fn drain_platform(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildCompletions,
    ) {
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
                let (ended, errors) =
                    if job_status(session, job_id) == Some(EditorJobStatus::Cancelled) {
                        (PlayerBuildResult::Cancelled, Vec::new())
                    } else {
                        changed(update, &[EditorRefreshHint::Console]);
                        match result {
                            Ok(summary) => {
                                session.push_console_entry(ConsoleEntry::info(
                                    format!("Build succeeded: {}.", summary.label),
                                    "build",
                                ));
                                session.complete_job(job_id, "Build complete.");
                                (PlayerBuildResult::Succeeded, Vec::new())
                            }
                            Err(project::PlatformBuildError::Cancelled) => {
                                session.cancel_job(job_id);
                                (PlayerBuildResult::Cancelled, Vec::new())
                            }
                            Err(error) => {
                                session.push_console_entry(ConsoleEntry::error(
                                    error.to_string(),
                                    "build",
                                ));
                                session.fail_job(
                                    job_id,
                                    EditorCommandErrorKind::ExternalTool,
                                    "Build failed.",
                                );
                                (PlayerBuildResult::Failed, vec![error.to_string()])
                            }
                        }
                    };
                if let Some((_, build, started)) = self.player.take_if(|(id, _, _)| *id == job_id) {
                    self.player_builds.push((
                        Some(job_id),
                        PlayerBuildReport {
                            build,
                            result: ended,
                            duration: started.elapsed(),
                            errors,
                        },
                    ));
                }
                self.finish(job_id);
                update.events.push(BuildEvent::Finished { job_id });
                changed(update, &[EditorRefreshHint::Jobs]);
            }
        }
    }
}
