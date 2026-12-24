use std::{
    fs::{self, File, Permissions},
    io::{self, Read},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
};

use rustix::{
    io::Errno,
    process::{
        Pid, RawPid, Signal, WaitId, WaitIdOptions, getpgid, kill_process_group, test_kill_process_group, waitid,
    },
};

use crate::{ProcessContainmentGuarantee, display_output};

pub(super) const GUARANTEE: ProcessContainmentGuarantee = ProcessContainmentGuarantee::ProcessGroupOnly;

pub(super) fn process_is_running(pid: u32) -> std::io::Result<bool> {
    let Ok(pid) = process_id(pid) else {
        return Ok(false);
    };
    match rustix::process::test_kill_process(pid) {
        Ok(()) | Err(Errno::PERM) => Ok(true),
        Err(Errno::SRCH) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Has `tee` write the file from a pipe, so that only `tee` ever has it open
/// for writing. The sync goes through a handle that only reads.
pub(super) fn write_staged_executable(staging: &Path, contents: &mut impl Read) -> io::Result<()> {
    let mut writer = Command::new("tee")
        .arg("--")
        .arg(staging)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| io::Error::new(error.kind(), format!("start tee: {error}")))?;
    let copied = writer
        .stdin
        .take()
        .map(|mut pipe| io::copy(contents, &mut pipe))
        .transpose();
    let written = writer.wait_with_output()?;
    if !written.status.success() {
        return Err(io::Error::other(display_output(&written.stderr)));
    }
    copied?;
    fs::set_permissions(staging, Permissions::from_mode(0o755))?;
    File::open(staging)?.sync_all()
}

pub(super) fn child_has_exited(child: &mut Child) -> std::io::Result<bool> {
    waitid(
        WaitId::Pid(process_id(child.id())?),
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
    )
    .map(|status| status.is_some())
    .map_err(Into::into)
}

pub(super) fn wait_error_means_reaped(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(Errno::CHILD.raw_os_error())
}

pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

pub(super) fn abort_prepared(child: &Child) -> std::io::Result<()> {
    signal_group(process_id(child.id())?, Signal::KILL)
}

pub(super) fn prepared_is_empty(child_id: u32) -> std::io::Result<bool> {
    ProcessGroup {
        id: process_id(child_id)?,
    }
    .is_empty()
}

fn process_id(child_id: u32) -> std::io::Result<Pid> {
    let raw_id = RawPid::try_from(child_id).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "child process identifier does not fit the platform PID type",
        )
    })?;
    Pid::from_raw(raw_id).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "child process identifier must be nonzero",
        )
    })
}

#[derive(Debug)]
pub(super) struct ProcessGroup {
    id: Pid,
}

impl ProcessGroup {
    pub(super) fn attach(child: &Child) -> std::io::Result<Self> {
        let child_id = process_id(child.id())?;
        let process_group = match getpgid(Some(child_id)) {
            Ok(process_group) => process_group,
            // A child that has exited but has not been reaped yet is refused
            // here: macOS answers `getpgid` for live processes only, and a
            // short-lived child routinely finishes before the parent asks. Its
            // group needs no lookup, because `prepare` makes the child its own
            // group leader before it execs, so the group is the child's own
            // identifier and holds nothing beyond the child.
            Err(Errno::SRCH) => return Ok(Self { id: child_id }),
            Err(error) => return Err(error.into()),
        };
        if process_group != child_id {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("child {child_id} is not the leader of its process group; prepare the command before spawning"),
            ));
        }
        Ok(Self { id: process_group })
    }

    pub(super) fn request_stop(&self) -> std::io::Result<()> {
        signal_group(self.id, Signal::TERM)
    }

    pub(super) fn terminate(&self) -> std::io::Result<()> {
        signal_group(self.id, Signal::KILL)
    }

    pub(super) fn is_empty(&self) -> std::io::Result<bool> {
        match test_kill_process_group(self.id) {
            Ok(()) | Err(Errno::PERM) => Ok(false),
            Err(Errno::SRCH) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }
}

fn signal_group(process_group: Pid, signal: Signal) -> std::io::Result<()> {
    // The group is gone when no process holds the identifier, and it holds
    // nothing this process can act on when the kernel refuses: every process
    // spawned here inherits this process's real user id, so a refusal means the
    // group has only exits waiting to be reaped, or its identifier has been
    // recycled by another owner. Neither leaves anything to signal.
    match kill_process_group(process_group, signal) {
        Ok(()) | Err(Errno::SRCH | Errno::PERM) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[path = "tests/unix.rs"]
mod tests;
