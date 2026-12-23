use super::{PendingPlayBuilds, PlayBuildCheck, check_play_builds};
use crate::builds::BuildRoles;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Debug, thiserror::Error)]
pub enum PlayBuildGateError {
    #[error(transparent)]
    Spawn(#[from] std::io::Error),

    #[error(transparent)]
    WorkerDisconnected(#[from] std::sync::mpsc::RecvError),
}

pub enum PlayBuildPoll {
    Pending,
    Cancelled,
    Ready(Result<PlayBuildCheck, PlayBuildGateError>),
}

#[derive(Default)]
pub struct PlayBuildGate {
    checking: Option<(PathBuf, Receiver<PlayBuildCheck>)>,
    pending: Option<(PathBuf, PendingPlayBuilds)>,
}

impl PlayBuildGate {
    /// Check what the children of `roles` need built. `false` when a check of
    /// this project already runs or waits for its answer.
    pub fn begin(&mut self, project: &Path, roles: BuildRoles) -> Result<bool, PlayBuildGateError> {
        if self.checking.as_ref().is_some_and(|(path, _)| path == project)
            || self.pending.as_ref().is_some_and(|(path, _)| path == project)
        {
            return Ok(false);
        }
        self.cancel();
        let root = project.to_owned();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("play-build-check".into())
            .spawn(move || {
                let _ = sender.send(check_play_builds(&root, roles));
            })?;
        self.checking = Some((project.to_owned(), receiver));
        Ok(true)
    }

    pub fn poll(&mut self, project: &Path) -> PlayBuildPoll {
        let Some((path, receiver)) = self.checking.as_ref() else {
            return PlayBuildPoll::Cancelled;
        };
        if path != project {
            self.cancel();
            return PlayBuildPoll::Cancelled;
        }
        let result = match receiver.try_recv() {
            Err(TryRecvError::Empty) => return PlayBuildPoll::Pending,
            Err(TryRecvError::Disconnected) => Err(PlayBuildGateError::WorkerDisconnected(std::sync::mpsc::RecvError)),
            Ok(check) => Ok(check),
        };
        self.checking = None;
        if let Ok(check) = &result {
            let pending = check.pending();
            if pending.any() {
                self.pending = Some((project.to_owned(), pending));
            }
        }
        PlayBuildPoll::Ready(result)
    }

    pub fn take_pending(&mut self, project: &Path) -> Option<PendingPlayBuilds> {
        let (path, pending) = self.pending.take()?;
        (path == project).then_some(pending)
    }

    pub fn cancel(&mut self) {
        self.checking = None;
        self.pending = None;
    }

    #[cfg(test)]
    pub(crate) fn wait_for_worker(&mut self) {
        let (project, receiver) = self.checking.take().expect("a build check is running");
        let check = receiver.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        // Leave the result queued so tests can settle a build before polling it.
        let (sender, receiver) = mpsc::channel();
        assert!(sender.send(check).is_ok());
        self.checking = Some((project, receiver));
    }
}

#[cfg(test)]
#[path = "../tests/play_build_gate.rs"]
mod tests;
