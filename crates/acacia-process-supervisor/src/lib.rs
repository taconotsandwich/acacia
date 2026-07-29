use std::process::{Child, Command};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub fn child_has_exited(child: &mut Child) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        unix::child_has_exited(child)
    }
    #[cfg(not(unix))]
    {
        child.try_wait().map(|status| status.is_some())
    }
}

pub fn wait_error_means_reaped(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::wait_error_means_reaped(error)
    }
    #[cfg(not(unix))]
    {
        let _ = error;
        false
    }
}

#[derive(Debug)]
pub struct ProcessContainment {
    #[cfg(unix)]
    process_group: unix::ProcessGroup,
    #[cfg(windows)]
    job: windows::Job,
}

impl ProcessContainment {
    pub fn prepare(command: &mut Command) {
        #[cfg(unix)]
        {
            unix::prepare(command);
        }
        #[cfg(not(unix))]
        {
            let _ = command;
        }
    }

    pub fn attach(child: &Child) -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                job: windows::Job::attach(child)?,
            })
        }
        #[cfg(unix)]
        {
            Ok(Self {
                process_group: unix::ProcessGroup::attach(child)?,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = child;
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }

    pub fn terminate(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            self.process_group.terminate()
        }
        #[cfg(windows)]
        {
            self.job.terminate()
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }
}
