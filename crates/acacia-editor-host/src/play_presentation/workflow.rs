use super::*;
use crate::play_builds::{PlayBuildPoll, PlayBuildPrompt};

pub enum PlayBuildProgress {
    Waiting,
    Idle,
    Prompt(PlayBuildPrompt),
    Started(Option<ScriptBuildStart>),
}

/// How a request to enter Play went on.
pub enum PlayEntry {
    /// Play runs.
    Entered(EditorCommandResult),
    /// Play starts once this build is done. A build that could not start has
    /// failed, and then Play does not.
    Building(ScriptBuildStart),
}

impl PlayEntry {
    /// The build that comes first, or `None` where Play runs.
    pub fn into_build(self) -> Option<ScriptBuildStart> {
        match self {
            Self::Entered(_) => None,
            Self::Building(start) => Some(start),
        }
    }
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
            PlayBuildPoll::Ready(Err(error)) => Err(PlayError::backend(error.to_string()).into()),
            PlayBuildPoll::Ready(Ok(check)) => {
                if let Some(progress) = self.settle_checked_build(check.pending())? {
                    return Ok(progress);
                }
                if let Some(start) = self.wait_for_running_build(background, check.pending(), false, None) {
                    return Ok(PlayBuildProgress::Started(Some(start)));
                }
                if let Some(prompt) = check.prompt() {
                    return Ok(PlayBuildProgress::Prompt(prompt));
                }
                self.enter_or_recover(background, surface, None)
                    .map(|entry| PlayBuildProgress::Started(entry.into_build()))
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
        let entry = match decision {
            RebuildDecision::Build => self.build_then_play(background, pending, surface, None),
            RebuildDecision::PlayAnyway => self.enter_or_build(background, surface, None),
            RebuildDecision::Cancel => unreachable!(),
        };
        entry.map(PlayEntry::into_build)
    }

    pub fn complete_build_update(&self, update: &mut crate::builds::BuildUpdate, surface: Option<RenderBufferMetrics>) {
        if std::mem::take(&mut update.play_build_failed) {
            self.cancel_build_check();
            self.build_entry.take();
        }
        if !std::mem::take(&mut update.enter_play) {
            return;
        }
        let plan = match self.build_entry.take() {
            BuildEntry::Cancelled => return,
            BuildEntry::Waiting { plan } => plan,
            BuildEntry::Idle => None,
        };
        if let Err(error) = self.enter_plan(surface, plan.as_deref()) {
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
        decided: bool,
        plan: Option<&str>,
    ) -> Option<ScriptBuildStart> {
        let mut start = background.reuse_play_build(&self.session.borrow(), pending, decided)?;
        self.build_gate.borrow_mut().cancel();
        self.checked_build.set(CheckedBuild::Idle);
        *self.build_entry.borrow_mut() = BuildEntry::Waiting {
            plan: plan.map(str::to_owned),
        };
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info(&start.result.message, "play"));
        start
            .result
            .extend_refresh([acacia_editor::session::EditorRefreshHint::Console]);
        Some(start)
    }

    fn settle_checked_build(&self, pending: PendingPlayBuilds) -> Result<Option<PlayBuildProgress>, PlayActionError> {
        let CheckedBuild::Watching(job_id) = self.checked_build.replace(CheckedBuild::Idle) else {
            return Ok(None);
        };
        let Some(job) = self.session.borrow().jobs().into_iter().find(|job| job.id == job_id) else {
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
                self.begin_build_check()
                    .map_err(|error| PlayError::backend(error.to_string()))?;
                if self.checked_build.get() == CheckedBuild::Idle {
                    // Keep the rescan cancellable after its build has finished.
                    self.checked_build.set(CheckedBuild::Refreshing);
                }
                Ok(Some(PlayBuildProgress::Waiting))
            }
            EditorJobStatus::Failed | EditorJobStatus::Cancelled => {
                self.cancel_build_check();
                if job.status == EditorJobStatus::Cancelled {
                    crate::builds::report_play_build_cancelled(&mut self.session.borrow_mut(), job_id);
                }
                Ok(Some(PlayBuildProgress::Started(None)))
            }
            EditorJobStatus::Succeeded => Ok(None),
        }
    }
}
