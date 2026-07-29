use std::process::{Child, Command};

pub(super) use acacia_process_supervisor::{
    child_has_exited, wait_error_means_reaped, ProcessSpawnError, ProcessSpawnStage,
};

pub(super) struct ProcessContainment(acacia_process_supervisor::ProcessContainment);

impl ProcessContainment {
    pub(super) fn spawn(command: &mut Command) -> Result<(Child, Self), ProcessSpawnError> {
        acacia_process_supervisor::ProcessContainment::spawn(command)
            .map(|(child, containment)| (child, Self(containment)))
    }

    pub(super) fn terminate(&self) {
        let _ = self.0.terminate();
    }
}
