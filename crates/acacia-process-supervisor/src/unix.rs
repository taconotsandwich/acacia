use std::{
    os::unix::process::CommandExt,
    process::{Child, Command},
};

use crate::ProcessContainmentGuarantee;

pub(super) const GUARANTEE: ProcessContainmentGuarantee =
    ProcessContainmentGuarantee::ProcessGroupOnly;

pub(super) fn child_has_exited(child: &mut Child) -> std::io::Result<bool> {
    let mut information = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            child.id() as libc::id_t,
            information.as_mut_ptr(),
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result == -1 {
        return Err(std::io::Error::last_os_error());
    }
    let information = unsafe { information.assume_init() };
    Ok(unsafe { information.si_pid() } != 0)
}

pub(super) fn wait_error_means_reaped(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(libc::ECHILD)
}

pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

pub(super) fn abort_prepared(child: &Child) -> std::io::Result<()> {
    let process_id = libc::pid_t::try_from(child.id()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "child process identifier does not fit the platform PID type",
        )
    })?;
    let result = unsafe { libc::kill(-process_id, libc::SIGKILL) };
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(())
    } else {
        Err(error)
    }
}

pub(super) fn prepared_is_empty(process_id: u32) -> std::io::Result<bool> {
    let process_group = libc::pid_t::try_from(process_id).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "child process identifier does not fit the platform PID type",
        )
    })?;
    ProcessGroup { id: process_group }.is_empty()
}

#[derive(Debug)]
pub(super) struct ProcessGroup {
    id: libc::pid_t,
}

impl ProcessGroup {
    pub(super) fn attach(child: &Child) -> std::io::Result<Self> {
        let child_id = libc::pid_t::try_from(child.id()).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "child process identifier does not fit the platform PID type",
            )
        })?;
        let process_group = unsafe { libc::getpgid(child_id) };
        if process_group == -1 {
            return Err(std::io::Error::last_os_error());
        }
        if process_group != child_id {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "child {child_id} is not the leader of its process group; prepare the command before spawning"
                ),
            ));
        }
        Ok(Self { id: process_group })
    }

    pub(super) fn terminate(&self) -> std::io::Result<()> {
        let result = unsafe { libc::kill(-self.id, libc::SIGKILL) };
        if result == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(error)
        }
    }

    pub(super) fn is_empty(&self) -> std::io::Result<bool> {
        let result = unsafe { libc::kill(-self.id, 0) };
        if result == 0 {
            return Ok(false);
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(true),
            Some(libc::EPERM) => Ok(false),
            _ => Err(error),
        }
    }
}
