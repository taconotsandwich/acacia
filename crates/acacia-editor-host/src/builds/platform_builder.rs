use super::*;
use std::cell::RefCell;

pub(crate) trait PlatformBuilder: Send + Sync {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<project::PlatformBuildParams, project::PlatformBuildError>;
    fn run(
        &self,
        params: &project::PlatformBuildParams,
        cancel: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<project::PlatformBuildSummary, project::PlatformBuildError>;
}

pub(super) struct CommandPlatformBuilder;

impl PlatformBuilder for CommandPlatformBuilder {
    fn prepare(
        &self,
        project: &str,
        target: &str,
        profile: &str,
        run: bool,
    ) -> Result<project::PlatformBuildParams, project::PlatformBuildError> {
        project::prepare_platform_build_params(project, target, profile, run)
    }
    fn run(
        &self,
        params: &project::PlatformBuildParams,
        cancel: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<project::PlatformBuildSummary, project::PlatformBuildError> {
        project::run_platform_build_blocking(params, cancel, output)
    }
}

impl BuildService {
    pub(crate) fn wait_platform(
        &mut self,
        session: &RefCell<EditorSession>,
        job_id: EditorJobId,
        mut imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> Result<PlayerBuildReport, String> {
        loop {
            if let Some(index) = self
                .player_builds
                .iter()
                .position(|(id, _)| *id == Some(job_id))
            {
                return Ok(self.player_builds.remove(index).1);
            }
            if !self.owns(job_id, BuildKind::Platform) {
                return Err("The requested player build has no completion report".into());
            }
            if let Some(watcher) = imports.as_mut() {
                watcher.advance_build_handoff(&mut session.borrow_mut());
            }
            let message = match self.platform_rx.recv_timeout(Duration::from_millis(15)) {
                Ok(message) => message,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(error) => return Err(error.to_string()),
            };
            self.apply_platform_message(
                &mut session.borrow_mut(),
                &mut BuildCompletions::default(),
                message,
            );
        }
    }
}

#[cfg(test)]
impl BuildService {
    pub(crate) fn set_platform_builder(&mut self, builder: std::sync::Arc<dyn PlatformBuilder>) {
        self.builder = builder;
    }
}
