use std::{
    ffi::OsString,
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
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
            Ok(()) | Err(Errno::PERM) => Ok(group_holds_only_non_leader_zombies(self.id)),
            Err(Errno::SRCH) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    pub(super) fn holds_only(&self, programs: &[&str]) -> bool {
        group_programs(self.id).is_some_and(|running| {
            running
                .iter()
                .all(|name| programs.iter().any(|program| name == program))
        })
    }

    pub(super) fn describe_remaining(&self) -> String {
        describe_process_group(self.id)
    }
}

/// What `sh` runs to watch for the end of the process that started a group:
/// a line on its standard input lets it go, and the end of that input without
/// one has it kill the group named by its first argument.
const PARENT_WATCH_SCRIPT: &str = "if read -r line; then exit 0; fi; kill -s KILL -- \"-$1\"";

/// Ends a process group once the process that started it is gone, however it
/// went. A `sh` of a group of its own reads a pipe that only this process
/// writes to: the end of this process closes the pipe, and `sh` kills the
/// group. Dropping the watch lets `sh` go without that.
#[derive(Debug)]
pub(super) struct ParentWatch {
    release: Option<ChildStdin>,
    watcher: Child,
}

impl ParentWatch {
    pub(super) fn start(group: &ProcessGroup) -> io::Result<Self> {
        let mut watcher = Command::new("/bin/sh")
            .args(["-c", PARENT_WATCH_SCRIPT, "sh"])
            .arg(group.id.as_raw_nonzero().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|error| io::Error::new(error.kind(), format!("start sh: {error}")))?;
        let release = watcher.stdin.take();
        Ok(Self { release, watcher })
    }
}

impl Drop for ParentWatch {
    fn drop(&mut self) {
        if let Some(mut release) = self.release.take() {
            let _ = release.write_all(b"\n");
        }
        let _ = self.watcher.wait();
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

#[cfg(target_os = "linux")]
fn group_holds_only_non_leader_zombies(group: Pid) -> bool {
    let target_pgrp = group.as_raw_nonzero().get();
    two_pass_procfs_group_is_empty(
        procfs_non_leader_zombies(Path::new("/proc"), target_pgrp),
        || procfs_non_leader_zombies(Path::new("/proc"), target_pgrp),
        || matches!(test_kill_process_group(group), Err(Errno::SRCH)),
    )
}

#[cfg(not(target_os = "linux"))]
fn read_ps_process_table() -> io::Result<std::process::Output> {
    let mut command = Command::new("/bin/ps");
    command.args(["-Aww", "-o", "pid=,ppid=,pgid=,state=,command="]);
    command.stdin(Stdio::null());
    command.output()
}

#[cfg(not(target_os = "linux"))]
fn group_holds_only_non_leader_zombies(group: Pid) -> bool {
    let output = match read_ps_process_table() {
        Ok(output) if output.status.success() => output,
        _ => return false,
    };
    match ps_group_non_leader_zombies(&String::from_utf8_lossy(&output.stdout), group.as_raw_nonzero().get()) {
        Some(true) => true,
        Some(false) => matches!(test_kill_process_group(group), Err(Errno::SRCH)),
        None => false,
    }
}

#[cfg(any(test, target_os = "linux"))]
fn two_pass_procfs_group_is_empty(
    first: Option<std::collections::BTreeSet<RawPid>>,
    second: impl FnOnce() -> Option<std::collections::BTreeSet<RawPid>>,
    group_gone: impl FnOnce() -> bool,
) -> bool {
    let Some(first) = first else {
        return false;
    };
    if first.is_empty() {
        return group_gone();
    }
    let Some(second) = second() else {
        return false;
    };
    if second.is_empty() {
        group_gone()
    } else {
        second.is_subset(&first)
    }
}

#[cfg(any(test, target_os = "linux"))]
fn procfs_non_leader_zombies(proc_root: &Path, target_pgrp: RawPid) -> Option<std::collections::BTreeSet<RawPid>> {
    let entries = fs::read_dir(proc_root).ok()?;
    let mut zombies = std::collections::BTreeSet::new();
    for entry in entries {
        let entry = entry.ok()?;
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<RawPid>().ok()) else {
            continue;
        };
        let raw_stat = match fs::read_to_string(entry.path().join("stat")) {
            Ok(raw_stat) => raw_stat,
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(Errno::SRCH.raw_os_error()) =>
            {
                continue;
            }
            Err(_) => return None,
        };
        let stat = parse_proc_stat(&raw_stat)?;
        if stat.pgrp != target_pgrp {
            continue;
        }
        if pid == target_pgrp || !matches!(stat.state, "Z" | "X" | "x") || stat.num_threads > 1 {
            return None;
        }
        zombies.insert(pid);
    }
    Some(zombies)
}

#[cfg(any(test, not(target_os = "linux")))]
fn ps_group_non_leader_zombies(ps_output: &str, target_pgrp: RawPid) -> Option<bool> {
    let mut saw_zombie = false;
    for line in ps_output.lines() {
        let Some((pid_str, rest)) = split_token(line) else {
            continue;
        };
        let Some((_, rest)) = split_token(rest) else {
            continue;
        };
        let Some((pgid_str, rest)) = split_token(rest) else {
            continue;
        };
        let Some((state, _)) = split_token(rest) else {
            continue;
        };
        let (Ok(pid), Ok(pgid)) = (pid_str.parse::<RawPid>(), pgid_str.parse::<RawPid>()) else {
            continue;
        };
        if pgid != target_pgrp {
            continue;
        }
        if pid == target_pgrp || !state.starts_with('Z') {
            return None;
        }
        saw_zombie = true;
    }
    Some(saw_zombie)
}

/// The executable file names of a group's processes, those that only wait to be
/// reaped left out. `None` when one of them cannot be read.
#[cfg(target_os = "linux")]
fn group_programs(group: Pid) -> Option<Vec<OsString>> {
    let gone = |error: &io::Error| {
        error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(Errno::SRCH.raw_os_error())
    };
    let mut programs = Vec::new();
    for entry in fs::read_dir("/proc").ok()? {
        let entry = entry.ok()?;
        if entry
            .file_name()
            .to_str()
            .is_none_or(|name| name.parse::<RawPid>().is_err())
        {
            continue;
        }
        let raw_stat = match fs::read_to_string(entry.path().join("stat")) {
            Ok(raw_stat) => raw_stat,
            Err(error) if gone(&error) => continue,
            Err(_) => return None,
        };
        let stat = parse_proc_stat(&raw_stat)?;
        if stat.pgrp != group.as_raw_nonzero().get() || (matches!(stat.state, "Z" | "X" | "x") && stat.num_threads <= 1)
        {
            continue;
        }
        match fs::read_link(entry.path().join("exe")) {
            Ok(executable) => programs.push(executable.file_name()?.to_owned()),
            Err(error) if gone(&error) => {}
            Err(_) => return None,
        }
    }
    Some(programs)
}

/// The executable file names of a group's processes, those that only wait to be
/// reaped left out. `None` when they cannot be read.
#[cfg(not(target_os = "linux"))]
fn group_programs(group: Pid) -> Option<Vec<OsString>> {
    let output = Command::new("/bin/ps")
        .args(["-Aww", "-o", "pgid=,state=,comm="])
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    parse_ps_programs(&String::from_utf8_lossy(&output.stdout), group.as_raw_nonzero().get())
}

#[cfg(any(test, not(target_os = "linux")))]
fn parse_ps_programs(ps_output: &str, target_pgrp: RawPid) -> Option<Vec<OsString>> {
    let mut programs = Vec::new();
    for line in ps_output.lines() {
        let Some((pgid, rest)) = split_token(line) else {
            continue;
        };
        if pgid.parse() != Ok(target_pgrp) {
            continue;
        }
        let (state, executable) = split_token(rest)?;
        if !state.starts_with('Z') {
            programs.push(Path::new(executable.trim()).file_name()?.to_owned());
        }
    }
    Some(programs)
}

#[cfg(target_os = "linux")]
fn describe_process_group(group: Pid) -> String {
    describe_procfs_group(Path::new("/proc"), group.as_raw_nonzero().get())
}

#[cfg(not(target_os = "linux"))]
fn describe_process_group(group: Pid) -> String {
    let output = match read_ps_process_table() {
        Ok(output) => output,
        Err(error) => return format!("run /bin/ps: {error}"),
    };
    if !output.status.success() {
        return format!(
            "/bin/ps exited with {}: {}",
            output.status,
            display_output(&output.stderr)
        );
    }
    parse_ps_group(&String::from_utf8_lossy(&output.stdout), group.as_raw_nonzero().get())
}

#[cfg(any(test, target_os = "linux"))]
fn describe_procfs_group(proc_root: &Path, target_pgrp: RawPid) -> String {
    let entries = match fs::read_dir(proc_root) {
        Ok(entries) => entries,
        Err(error) => return format!("read {}: {error}", proc_root.display()),
    };
    let mut members = std::collections::BTreeMap::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<RawPid>().ok()) else {
            continue;
        };
        let proc_dir = entry.path();
        let Ok(raw_stat) = fs::read_to_string(proc_dir.join("stat")) else {
            continue;
        };
        let Some(stat) = parse_proc_stat(&raw_stat) else {
            continue;
        };
        if stat.pgrp != target_pgrp {
            continue;
        }
        let cmdline = fs::read(proc_dir.join("cmdline")).unwrap_or_default();
        let rendered_cmd = format_cmdline(&cmdline);
        members.insert(
            pid,
            format!(
                "pid={pid} ppid={} state={} comm={} cmd={rendered_cmd}",
                stat.ppid, stat.state, stat.comm
            ),
        );
    }
    if members.is_empty() {
        "none".to_owned()
    } else {
        members.into_values().collect::<Vec<_>>().join(", ")
    }
}

#[cfg(any(test, target_os = "linux"))]
#[derive(Debug, Eq, PartialEq)]
struct ProcStat<'a> {
    comm: &'a str,
    state: &'a str,
    ppid: RawPid,
    pgrp: RawPid,
    num_threads: u64,
}

#[cfg(any(test, target_os = "linux"))]
fn parse_proc_stat(stat: &str) -> Option<ProcStat<'_>> {
    let (_, after_open) = stat.split_once('(')?;
    let (comm, rest) = after_open.rsplit_once(')')?;
    let mut fields = rest.split_ascii_whitespace();
    let state = fields.next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgrp = fields.next()?.parse().ok()?;
    let num_threads = fields.nth(14)?.parse().ok()?;
    Some(ProcStat {
        comm,
        state,
        ppid,
        pgrp,
        num_threads,
    })
}

#[cfg(any(test, target_os = "linux"))]
fn format_cmdline(cmdline: &[u8]) -> String {
    let trimmed = cmdline.strip_suffix(&[0]).unwrap_or(cmdline);
    if trimmed.is_empty() {
        return "<empty>".to_owned();
    }
    trimmed
        .split(|byte| *byte == 0)
        .map(|arg| format_arg(&String::from_utf8_lossy(arg)))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(any(test, target_os = "linux"))]
fn format_arg(arg: &str) -> String {
    if arg.is_empty() || arg.chars().any(|ch| ch.is_whitespace() || ch == '"' || ch == '\\') {
        format!("{arg:?}")
    } else {
        arg.to_owned()
    }
}

#[cfg(any(test, not(target_os = "linux")))]
fn parse_ps_group(ps_output: &str, target_pgrp: RawPid) -> String {
    let mut members = std::collections::BTreeMap::new();
    for line in ps_output.lines() {
        let Some((pid_str, rest)) = split_token(line) else {
            continue;
        };
        let Some((ppid_str, rest)) = split_token(rest) else {
            continue;
        };
        let Some((pgid_str, rest)) = split_token(rest) else {
            continue;
        };
        let Some((state, command)) = split_token(rest) else {
            continue;
        };
        let (Ok(pid), Ok(ppid), Ok(pgid)) = (
            pid_str.parse::<RawPid>(),
            ppid_str.parse::<RawPid>(),
            pgid_str.parse::<RawPid>(),
        ) else {
            continue;
        };
        if pgid != target_pgrp {
            continue;
        }
        let cmd = command.trim();
        let rendered = if cmd.is_empty() { "<empty>" } else { cmd };
        members.insert(pid, format!("pid={pid} ppid={ppid} state={state} cmd={rendered}"));
    }
    if members.is_empty() {
        "none".to_owned()
    } else {
        members.into_values().collect::<Vec<_>>().join(", ")
    }
}

#[cfg(any(test, not(target_os = "linux")))]
fn split_token(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let token = parts.next()?;
    if token.is_empty() {
        return None;
    }
    Some((token, parts.next().unwrap_or("")))
}

#[cfg(test)]
#[path = "tests/unix.rs"]
mod tests;
