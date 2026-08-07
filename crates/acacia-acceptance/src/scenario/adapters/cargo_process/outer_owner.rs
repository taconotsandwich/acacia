use std::ffi::{OsStr, OsString};

#[cfg(any(test, target_os = "linux"))]
const VERIFY_PROCESS_TOKEN_ENV: &str = "ACACIA_VERIFY_PROCESS_TOKEN";
#[cfg(any(test, target_os = "linux"))]
const MAX_ANCESTOR_DEPTH: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RetainedOuterProcessOwner {
    token: Option<OsString>,
    validate_runtime: bool,
    #[cfg(target_os = "linux")]
    process_pid: libc::pid_t,
    #[cfg(target_os = "linux")]
    process_group: libc::pid_t,
    #[cfg(target_os = "linux")]
    marker_owner_pid: libc::pid_t,
}

impl RetainedOuterProcessOwner {
    pub(super) fn capture() -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            let token = std::env::var_os(VERIFY_PROCESS_TOKEN_ENV);
            let process_pid = unsafe { libc::getpid() };
            let process_group = unsafe { libc::getpgid(process_pid) };
            if process_group < 0 {
                return Err(format!(
                    "inspect verifier-owned process group for process {process_pid}: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let marker_owner_pid = validate_linux_observation(
                token.as_deref(),
                process_pid,
                process_group,
                linux_parent_pid,
                linux_owner_is_acacia_dev,
            )?;
            return Ok(Self {
                token,
                validate_runtime: true,
                process_pid,
                process_group,
                marker_owner_pid,
            });
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(
                "cargo-process requires Linux verifier ancestry proof; this host has no reviewed complete outer containment handshake"
                    .to_owned(),
            )
        }
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        if !self.validate_runtime {
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        {
            let token = std::env::var_os(VERIFY_PROCESS_TOKEN_ENV);
            if token != self.token {
                return Err("outer verifier process marker changed after installation".to_owned());
            }
            let process_pid = unsafe { libc::getpid() };
            let process_group = unsafe { libc::getpgid(process_pid) };
            if process_group < 0 {
                return Err(format!(
                    "reinspect verifier-owned process group for process {process_pid}: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let marker_owner_pid = validate_linux_observation(
                token.as_deref(),
                process_pid,
                process_group,
                linux_parent_pid,
                linux_owner_is_acacia_dev,
            )?;
            if process_pid != self.process_pid
                || process_group != self.process_group
                || marker_owner_pid != self.marker_owner_pid
            {
                return Err(format!(
                    "outer verifier process ownership changed: expected process {}, group {}, marker owner {}; observed process {process_pid}, group {process_group}, marker owner {marker_owner_pid}",
                    self.process_pid, self.process_group, self.marker_owner_pid
                ));
            }
        }
        Ok(())
    }

    pub(super) fn token(&self) -> Option<&OsStr> {
        self.token.as_deref()
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        Self {
            token: None,
            validate_runtime: false,
            #[cfg(target_os = "linux")]
            process_pid: 1,
            #[cfg(target_os = "linux")]
            process_group: 1,
            #[cfg(target_os = "linux")]
            marker_owner_pid: 1,
        }
    }
}

#[cfg(any(test, target_os = "linux"))]
fn validate_linux_observation(
    token: Option<&OsStr>,
    process_pid: i32,
    process_group: i32,
    mut parent_of: impl FnMut(i32) -> Result<i32, String>,
    owner_is_verifier: impl FnOnce(i32) -> Result<bool, String>,
) -> Result<i32, String> {
    let marker_owner_pid = parse_marker_owner(token)?;
    if process_pid <= 1 || process_group <= 1 || marker_owner_pid <= 1 {
        return Err(format!(
            "cargo-process received invalid process ownership: process {process_pid}, group {process_group}, marker owner {marker_owner_pid}"
        ));
    }

    let mut lineage = Vec::new();
    let mut current = process_pid;
    for _ in 0..MAX_ANCESTOR_DEPTH {
        let parent = parent_of(current)?;
        if parent <= 0 || parent == current {
            return Err(format!(
                "cargo-process observed invalid parent PID {parent} for process {current}"
            ));
        }
        lineage.push(parent);
        if parent == 1 {
            break;
        }
        current = parent;
    }
    if lineage.last() != Some(&1) {
        return Err(format!(
            "cargo-process process ancestry exceeded {MAX_ANCESTOR_DEPTH} entries"
        ));
    }

    let owner_rank = lineage
        .iter()
        .position(|pid| *pid == marker_owner_pid)
        .map(|position| position + 1)
        .ok_or_else(|| {
            format!(
                "cargo-process verifier marker owner PID {marker_owner_pid} is not a live ancestor of process {process_pid}"
            )
        })?;
    if !owner_is_verifier(marker_owner_pid)? {
        return Err(format!(
            "cargo-process verifier marker owner PID {marker_owner_pid} is not the acacia-dev verifier executable"
        ));
    }
    let group_rank = if process_group == process_pid {
        0
    } else {
        lineage
            .iter()
            .position(|pid| *pid == process_group)
            .map(|position| position + 1)
            .ok_or_else(|| {
                format!(
                    "cargo-process group leader PID {process_group} is not a live ancestor of process {process_pid}"
                )
            })?
    };
    if group_rank >= owner_rank {
        return Err(format!(
            "cargo-process group leader PID {process_group} is not owned below verifier PID {marker_owner_pid}"
        ));
    }
    Ok(marker_owner_pid)
}

#[cfg(any(test, target_os = "linux"))]
fn parse_marker_owner(token: Option<&OsStr>) -> Result<i32, String> {
    let token = token
        .and_then(OsStr::to_str)
        .ok_or_else(|| "cargo-process requires the Unix verifier process marker".to_owned())?;
    let fields = token.split('-').collect::<Vec<_>>();
    let ["acacia", "verify", owner, sequence, timestamp] = fields.as_slice() else {
        return Err("cargo-process received a malformed Unix verifier process marker".to_owned());
    };
    let owner = owner
        .parse::<i32>()
        .map_err(|_| "cargo-process verifier marker has an invalid owner PID".to_owned())?;
    sequence
        .parse::<u64>()
        .map_err(|_| "cargo-process verifier marker has an invalid sequence".to_owned())?;
    timestamp
        .parse::<u128>()
        .map_err(|_| "cargo-process verifier marker has an invalid timestamp".to_owned())?;
    Ok(owner)
}

#[cfg(target_os = "linux")]
fn linux_parent_pid(pid: libc::pid_t) -> Result<libc::pid_t, String> {
    let path = format!("/proc/{pid}/stat");
    let stat = std::fs::read_to_string(&path)
        .map_err(|error| format!("read verifier ancestry `{path}`: {error}"))?;
    let (_, fields) = stat
        .rsplit_once(") ")
        .ok_or_else(|| format!("verifier ancestry `{path}` has malformed stat data"))?;
    fields
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("verifier ancestry `{path}` has no parent PID"))?
        .parse::<libc::pid_t>()
        .map_err(|error| format!("parse verifier ancestry `{path}` parent PID: {error}"))
}

#[cfg(target_os = "linux")]
fn linux_owner_is_acacia_dev(pid: libc::pid_t) -> Result<bool, String> {
    let path = format!("/proc/{pid}/exe");
    let executable = std::fs::read_link(&path)
        .map_err(|error| format!("inspect verifier executable `{path}`: {error}"))?;
    Ok(executable.file_name() == Some(OsStr::new("acacia-dev")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parent_of(pid: i32) -> Result<i32, String> {
        match pid {
            73 => Ok(52),
            52 => Ok(41),
            41 => Ok(7),
            7 => Ok(1),
            _ => Err(format!("unexpected test PID {pid}")),
        }
    }

    #[test]
    fn linux_owner_requires_marker_ancestor_and_owned_process_group() {
        let valid = OsStr::new("acacia-verify-41-2-3");
        assert_eq!(
            validate_linux_observation(Some(valid), 73, 52, parent_of, |_| Ok(true)).unwrap(),
            41
        );
        assert!(
            validate_linux_observation(None, 73, 52, parent_of, |_| Ok(true))
                .unwrap_err()
                .contains("requires the Unix verifier process marker")
        );
        assert!(
            validate_linux_observation(Some(valid), 73, 70, parent_of, |_| Ok(true))
                .unwrap_err()
                .contains("group leader PID 70 is not a live ancestor")
        );
        let unrelated = OsStr::new("acacia-verify-99-2-3");
        assert!(
            validate_linux_observation(Some(unrelated), 73, 52, parent_of, |_| Ok(true))
                .unwrap_err()
                .contains("is not a live ancestor")
        );
        assert!(
            validate_linux_observation(Some(valid), 73, 52, parent_of, |_| Ok(false))
                .unwrap_err()
                .contains("is not the acacia-dev verifier executable")
        );
        let owner_as_group = OsStr::new("acacia-verify-52-2-3");
        assert!(
            validate_linux_observation(Some(owner_as_group), 73, 52, parent_of, |_| Ok(true))
                .unwrap_err()
                .contains("is not owned below verifier")
        );
        assert!(
            validate_linux_observation(Some(valid), 73, 7, parent_of, |_| Ok(true))
                .unwrap_err()
                .contains("is not owned below verifier")
        );
    }
}
