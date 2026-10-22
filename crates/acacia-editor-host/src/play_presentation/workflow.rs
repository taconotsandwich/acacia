use super::*;
use crate::play_builds::{PlayBuildPoll, PlayBuildPrompt};

pub enum PlayBuildProgress {
    Waiting,
    Idle,
    Prompt(PlayBuildPrompt),
    Started(Option<ScriptBuildStart>),
}

#[derive(Clone, Copy)]
pub enum RebuildDecision {
    Build,
    PlayAnyway,
    Cancel,
}

impl PlayPresentation {
    pub fn advance_build_check(
        &self,
        background: &BackgroundWorkCoordinator,
        surface: Option<RenderBufferMetrics>,
    ) -> Result<PlayBuildProgress, PlayActionError> {
        match self.poll_build_check() {
            PlayBuildPoll::Pending => Ok(PlayBuildProgress::Waiting),
            PlayBuildPoll::Cancelled => Ok(PlayBuildProgress::Idle),
            PlayBuildPoll::Ready(Err(error)) => Err(PlayError::backend(error).into()),
            PlayBuildPoll::Ready(Ok(check)) => {
                if let Some(progress) = self.settle_checked_build(check.pending())? {
                    return Ok(progress);
                }
                if let Some(start) = self.wait_for_running_build(background, check.pending()) {
                    return Ok(PlayBuildProgress::Started(Some(start)));
                }
                if let Some(prompt) = check.prompt() {
                    return Ok(PlayBuildProgress::Prompt(prompt));
                }
                self.enter_or_build_native_plugins(background, surface)
                    .map(PlayBuildProgress::Started)
            }
        }
    }

    pub fn decide_rebuild(
        &self,
        decision: RebuildDecision,
        background: &BackgroundWorkCoordinator,
        surface: Option<RenderBufferMetrics>,
    ) -> Result<Option<ScriptBuildStart>, PlayActionError> {
        if matches!(decision, RebuildDecision::Cancel) {
            self.cancel_build_check();
            return Ok(None);
        }
        let Some(pending) = self.take_pending_builds() else {
            return Ok(None);
        };
        match decision {
            RebuildDecision::Build => self.build_then_play(background, pending, surface),
            RebuildDecision::PlayAnyway => self.enter_or_build_native_plugins(background, surface),
            RebuildDecision::Cancel => unreachable!(),
        }
    }

    pub fn complete_build_update(
        &self,
        update: &mut crate::builds::BuildUpdate,
        surface: Option<RenderBufferMetrics>,
    ) {
        if std::mem::take(&mut update.play_build_failed) {
            self.cancel_build_check();
            self.build_entry.set(BuildEntry::Idle);
        }
        if !std::mem::take(&mut update.enter_play) {
            return;
        }
        if self.build_entry.replace(BuildEntry::Idle) == BuildEntry::Cancelled {
            return;
        }
        if let Err(error) = self.enter(surface) {
            self.report_error(&error.to_string());
            if !update
                .refresh_hints
                .contains(&acacia_editor::session::EditorRefreshHint::Console)
            {
                update
                    .refresh_hints
                    .push(acacia_editor::session::EditorRefreshHint::Console);
            }
        }
    }

    pub(super) fn wait_for_running_build(
        &self,
        background: &BackgroundWorkCoordinator,
        pending: PendingPlayBuilds,
    ) -> Option<ScriptBuildStart> {
        let mut start = background.reuse_play_build(&self.session.borrow(), pending)?;
        self.build_gate.borrow_mut().cancel();
        self.checked_build.set(CheckedBuild::Idle);
        self.build_entry.set(BuildEntry::Waiting);
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info(
                &start.result.message,
                "play",
            ));
        start
            .result
            .extend_refresh([acacia_editor::session::EditorRefreshHint::Console]);
        Some(start)
    }

    fn settle_checked_build(
        &self,
        pending: PendingPlayBuilds,
    ) -> Result<Option<PlayBuildProgress>, PlayActionError> {
        let CheckedBuild::Watching(job_id) = self.checked_build.replace(CheckedBuild::Idle) else {
            return Ok(None);
        };
        let Some(job) = self
            .session
            .borrow()
            .jobs()
            .into_iter()
            .find(|job| job.id == job_id)
        else {
            return Ok(None);
        };
        match job.status {
            EditorJobStatus::Queued | EditorJobStatus::Running => {
                self.checked_build.set(CheckedBuild::Watching(job_id));
                Ok(None)
            }
            EditorJobStatus::Succeeded if pending.any() => {
                // The check may have measured the old image before the build settled.
                self.build_gate.borrow_mut().cancel();
                self.begin_build_check().map_err(PlayError::backend)?;
                if self.checked_build.get() == CheckedBuild::Idle {
                    // Keep the rescan cancellable after its build has finished.
                    self.checked_build.set(CheckedBuild::Refreshing);
                }
                Ok(Some(PlayBuildProgress::Waiting))
            }
            EditorJobStatus::Failed | EditorJobStatus::Cancelled => {
                self.cancel_build_check();
                if job.status == EditorJobStatus::Cancelled {
                    crate::builds::report_play_build_cancelled(
                        &mut self.session.borrow_mut(),
                        job_id,
                    );
                }
                Ok(Some(PlayBuildProgress::Started(None)))
            }
            EditorJobStatus::Succeeded => Ok(None),
        }
    }
}
