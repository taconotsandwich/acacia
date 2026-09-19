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
        if !std::mem::take(&mut update.enter_play) {
            return;
        }
        if let Err(error) = self.enter(surface) {
            self.session.borrow_mut().push_console_entry(
                acacia_editor::state::ConsoleEntry::error(error.to_string(), "play"),
            );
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
}
