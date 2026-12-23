use super::*;
use crate::play_builds::PendingPlayBuilds;

impl BuildService {
    pub(crate) fn reuse_for_play(
        &mut self,
        session: &EditorSession,
        pending: PendingPlayBuilds,
    ) -> Option<ScriptBuildStart> {
        let active = self.active.as_ref()?;
        if active.cancel.is_cancelled() || job_status(session, active.job_id) != Some(EditorJobStatus::Running) {
            return None;
        }
        let (scripts, native_plugins) = match active.kind {
            BuildKind::Scripts if self.native_script_build => (active.roles, BuildRoles::CLIENT),
            BuildKind::Scripts => (active.roles, BuildRoles::default()),
            BuildKind::NativePlugins if pending.native_plugins.any() => (BuildRoles::default(), active.roles),
            _ => return None,
        };
        if !native_plugins.covers(pending.native_plugins) {
            return None;
        }
        // Scripts the running build leaves out are built after it, before Play.
        let mut remaining = pending.scripts.without(scripts);
        if let Some((_, BuildFollowUp::Scripts(next) | BuildFollowUp::ScriptsThenPlay(next))) = self.follow_up {
            remaining = remaining.with(next);
        }
        let follow_up = if remaining.any() {
            BuildFollowUp::ScriptsThenPlay(remaining)
        } else {
            BuildFollowUp::Play
        };
        let job_id = active.job_id;
        let job = session.jobs().into_iter().find(|job| job.id == job_id)?;
        self.follow_up = Some((job_id, follow_up));
        Some(ScriptBuildStart {
            result: EditorCommandResult::succeeded(
                format!("Play is waiting for {}.", job.label),
                "play",
                vec![EditorRefreshHint::Jobs],
            ),
            job_id: Some(job_id),
            worker_started: false,
        })
    }
}

impl BuildFollowUp {
    pub(super) fn includes_play(self) -> bool {
        matches!(self, Self::Play | Self::ScriptsThenPlay(_))
    }
}

pub(crate) fn report_play_build_cancelled(session: &mut EditorSession, job_id: EditorJobId) {
    if let Some(job) = session.jobs().iter().find(|job| job.id == job_id) {
        let message = format!("Play did not start because {} was cancelled.", job.label);
        session.push_console_entry(ConsoleEntry::error(message, "play"));
    }
}

#[cfg(test)]
#[path = "../tests/builds/play_wait.rs"]
mod tests;
