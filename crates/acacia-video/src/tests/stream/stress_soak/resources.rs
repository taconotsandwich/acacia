#[derive(Clone, Copy, Debug)]
pub(super) struct ProcessMetrics {
    pub(super) threads: usize,
    pub(super) handles: usize,
    pub(super) resident_bytes: u64,
}

#[cfg(target_os = "linux")]
pub(super) fn capture() -> Result<ProcessMetrics, String> {
    let status = std::fs::read_to_string("/proc/self/status")
        .map_err(|error| format!("read /proc/self/status: {error}"))?;
    let mut threads = None;
    let mut resident_bytes = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("Threads:") {
            threads = value.split_whitespace().next().and_then(|v| v.parse().ok());
        }
        if let Some(value) = line.strip_prefix("VmRSS:") {
            resident_bytes = value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .and_then(|kilobytes| kilobytes.checked_mul(1024));
        }
    }
    Ok(ProcessMetrics {
        threads: threads.ok_or_else(|| "Threads missing from /proc/self/status".to_string())?,
        handles: directory_entries("/proc/self/fd")?,
        resident_bytes: resident_bytes
            .ok_or_else(|| "VmRSS missing from /proc/self/status".to_string())?,
    })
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
    Ok(ProcessMetrics {
        threads: usize::try_from(task.pti_threadnum)
            .map_err(|_| format!("negative thread count {}", task.pti_threadnum))?,
        handles: directory_entries("/dev/fd")?,
        resident_bytes: task.pti_resident_size,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn capture() -> Result<ProcessMetrics, String> {
    Err(format!(
        "current RSS, thread, and open-handle probes are unavailable on {}",
        std::env::consts::OS
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn directory_entries(path: &str) -> Result<usize, String> {
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("read descriptor directory: {error}"))?;
    Ok(entries.filter(Result::is_ok).count())
}
