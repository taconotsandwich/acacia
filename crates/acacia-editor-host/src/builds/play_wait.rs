use super::*;
use crate::play_builds::PendingPlayBuilds;

impl BuildService {
    /// Have Play wait for the build that runs, and build after it what it
    /// leaves out of `pending`. `None` when no build runs that Play has to wait
    /// for. Until the builds of `pending` are `decided`, that is also one that
    /// makes none of them: the user may choose to play without.
    pub(crate) fn reuse_for_play(
        &mut self,
        session: &EditorSession,
        pending: PendingPlayBuilds,
        decided: bool,
    ) -> Option<ScriptBuildStart> {
        let active = self.active.as_ref()?;
        if active.cancel.is_cancelled() || job_status(session, active.job_id) != Some(EditorJobStatus::Running) {
            return None;
        }
        let (scripts, native_plugins) = match active.kind {
            BuildKind::Scripts if self.native_script_build => (active.roles, active.roles),
            BuildKind::Scripts => (active.roles, BuildRoles::default()),
            // Play that needs no build starts beside either of these.
            BuildKind::NativePlugins | BuildKind::Route if !pending.any() => return None,
            BuildKind::NativePlugins => (BuildRoles::default(), active.roles),
            BuildKind::Route => Default::default(),
        };
        let mut remaining = PendingPlayBuilds {
            scripts: pending.scripts.without(scripts),
            native_plugins: pending.native_plugins.without(native_plugins),
        };
        if !decided && pending.any() && remaining == pending {
            return None;
        }
        if let Some((_, planned)) = self.follow_up {
            let planned = planned.builds();
            remaining.scripts = remaining.scripts.with(planned.scripts);
            remaining.native_plugins = remaining.native_plugins.with(planned.native_plugins);
        }
        let follow_up = if remaining.native_plugins.any() {
            BuildFollowUp::PluginsThenPlay(remaining)
        } else {
            BuildFollowUp::scripts_then_play(remaining.scripts)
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
        matches!(self, Self::Play | Self::ScriptsThenPlay(_) | Self::PluginsThenPlay(_))
    }

    /// The builds it starts.
    fn builds(self) -> PendingPlayBuilds {
        match self {
            Self::None | Self::Play => PendingPlayBuilds::default(),
            Self::Scripts(scripts) | Self::ScriptsThenPlay(scripts) => PendingPlayBuilds {
                scripts,
                ..PendingPlayBuilds::default()
            },
            Self::PluginsThenPlay(builds) => builds,
        }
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
