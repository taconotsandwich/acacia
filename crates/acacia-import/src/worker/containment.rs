use std::process::{Child, Command};

pub(super) use acacia_process_supervisor::{child_has_exited, wait_error_means_reaped};

pub(super) struct ProcessContainment(acacia_process_supervisor::ProcessContainment);

impl ProcessContainment {
    pub(super) fn prepare(command: &mut Command) {
        acacia_process_supervisor::ProcessContainment::prepare(command);
    }

    pub(super) fn attach(child: &Child) -> std::io::Result<Self> {
        acacia_process_supervisor::ProcessContainment::attach(child)
            .map(Self)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::Unsupported {
                    std::io::Error::new(
                        std::io::ErrorKind::Unsupported,
                        "import worker process-tree containment requires Unix or Windows",
                    )
                } else {
                    error
                }
            })
    }

    pub(super) fn terminate(&self) {
        let _ = self.0.terminate();
    }
}
