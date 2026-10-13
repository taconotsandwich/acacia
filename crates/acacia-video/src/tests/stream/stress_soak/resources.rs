#[derive(Clone, Copy, Debug)]
pub(super) struct ProcessMetrics {
    pub(super) threads: usize,
    pub(super) handles: usize,
    /// Memory this process alone holds (macOS `phys_footprint`, Linux
    /// `RssAnon` plus `VmSwap`): anonymous pages whether resident, compressed,
    /// or swapped. Reclaim moves pages between those states without changing
    /// the sum, and skips the file-backed pages, such as this binary's code,
    /// that resident size counts and the kernel drops under memory pressure.
    pub(super) footprint_bytes: u64,
}

#[cfg(target_os = "linux")]
pub(super) fn capture() -> Result<ProcessMetrics, String> {
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|error| format!("read /proc/self/status: {error}"))?;
    let mut threads = None;
    let mut anonymous_bytes = None;
    let mut swapped_bytes = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("Threads:") {
            threads = value.split_whitespace().next().and_then(|v| v.parse().ok());
        }
        if let Some(value) = line.strip_prefix("RssAnon:") {
            anonymous_bytes = status_bytes(value);
        }
        if let Some(value) = line.strip_prefix("VmSwap:") {
            swapped_bytes = status_bytes(value);
        }
    }
    let anonymous_bytes =
        anonymous_bytes.ok_or_else(|| "RssAnon missing from /proc/self/status".to_string())?;
    let swapped_bytes =
        swapped_bytes.ok_or_else(|| "VmSwap missing from /proc/self/status".to_string())?;
    Ok(ProcessMetrics {
        threads: threads.ok_or_else(|| "Threads missing from /proc/self/status".to_string())?,
        handles: directory_entries("/proc/self/fd")?,
        footprint_bytes: anonymous_bytes
            .checked_add(swapped_bytes)
            .ok_or_else(|| "footprint overflow".to_string())?,
    })
}

#[cfg(target_os = "linux")]
fn status_bytes(value: &str) -> Option<u64> {
    value
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<u64>().ok())
        .and_then(|kilobytes| kilobytes.checked_mul(1024))
}

#[cfg(target_os = "macos")]
pub(super) fn capture() -> Result<ProcessMetrics, String> {
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>();
    let size_i32 = i32::try_from(size).map_err(|_| "proc_taskinfo size overflow".to_string())?;
    // SAFETY: `task` points to `size_i32` writable bytes of the exact record
    // requested by `PROC_PIDTASKINFO`, and `getpid` names this process.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size_i32,
        )
    };
    if written != size_i32 {
        return Err(format!(
            "proc_pidinfo wrote {written} of {size_i32} task-info bytes"
        ));
    }
    // SAFETY: the successful call above initialized the complete record.
    let task = unsafe { task.assume_init() };
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::zeroed();
    // SAFETY: `usage` points to a writable record of the exact layout
    // requested by `RUSAGE_INFO_V0`, and `getpid` names this process.
    let status = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V0,
            usage.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return Err(format!(
            "proc_pid_rusage failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: the successful call above initialized the complete record.
    let usage = unsafe { usage.assume_init() };
    Ok(ProcessMetrics {
        threads: usize::try_from(task.pti_threadnum)
            .map_err(|_| format!("negative thread count {}", task.pti_threadnum))?,
        handles: directory_entries("/dev/fd")?,
        footprint_bytes: usage.ri_phys_footprint,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn capture() -> Result<ProcessMetrics, String> {
    Err(format!(
        "memory footprint, thread, and open-handle probes are unavailable on {}",
        std::env::consts::OS
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn directory_entries(path: &str) -> Result<usize, String> {
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("read descriptor directory: {error}"))?;
    Ok(entries.filter(Result::is_ok).count())
}
