//! Cross-platform host telemetry, process-tree sampling, GPU probing, and child CPU accounting.

use std::process::ExitStatus;
#[cfg(target_os = "linux")]
use std::{collections::HashMap, path::PathBuf, time::Instant};
use std::{
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32},
    },
};

pub mod parsers;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// Sampled state for a single live OS process.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessSample {
    pub pid: u32,
    pub ppid: u32,
    pub rss_kib: u64,
    pub cpu_seconds: f64,
    pub command: String,
    pub exe_name: String,
}

/// Host physical memory totals in KiB.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostMemory {
    pub total_kib: u64,
    pub used_kib: u64,
}

/// Sampled GPU busy percentage (max across GPUs) and VRAM in use (summed KiB).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GpuUsage {
    pub busy_percent: u32,
    pub memory_used_kib: u64,
}

/// Complete host telemetry snapshot taken at one sampling tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostSnapshot {
    pub memory: HostMemory,
    pub disk_used_kib: u64,
    pub load_average_1m: Option<f64>,
    pub gpu: Option<GpuUsage>,
}

/// Result of waiting for a profiled child process to exit.
#[derive(Debug)]
pub struct ChildWaitResult {
    pub status: ExitStatus,
    pub cpu_seconds: f64,
}

/// Stateful helper for GPU counters that require delta readings (such as Intel DRM RC6).
#[derive(Debug, Default)]
pub struct GpuSamplerState {
    #[cfg(target_os = "linux")]
    pub(crate) prev_idle_ms: HashMap<PathBuf, (Instant, u64)>,
}

/// Extracts the normalized executable filename from a command line.
pub fn exe_basename(command: &str) -> String {
    let trimmed = command.trim_start();
    if trimmed.is_empty() {
        return String::new();
    }
    let first = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else if let Some(rest) = trimmed.strip_prefix('\'') {
        rest.split('\'').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };
    first.rsplit(['/', '\\']).next().unwrap_or(first).to_string()
}

/// Samples every visible process on the host.
pub fn sample_processes() -> Result<Vec<ProcessSample>, String> {
    sample_processes_with_profile_dir(None)
}

/// Samples every visible process on the host, passing `ACACIA_PROFILE` to helper probes on macOS.
pub fn sample_processes_with_profile_dir(profile_dir: Option<&Path>) -> Result<Vec<ProcessSample>, String> {
    #[cfg(unix)]
    {
        unix::sample_processes(profile_dir)
    }
    #[cfg(windows)]
    {
        let _ = profile_dir;
        windows::sample_processes()
    }
}

/// Reads total and in-use host physical memory in KiB.
pub fn host_memory() -> Result<HostMemory, String> {
    #[cfg(unix)]
    {
        unix::host_memory()
    }
    #[cfg(windows)]
    {
        windows::host_memory()
    }
}

/// Reads the 1-minute host load average, or `None` on platforms without load averages.
pub fn host_load_average_1m() -> Option<f64> {
    #[cfg(unix)]
    {
        unix::host_load_average_1m()
    }
    #[cfg(windows)]
    {
        None
    }
}

/// Reads used space in KiB on the filesystem containing `path`.
pub fn disk_used_kib(path: &Path) -> Result<u64, String> {
    #[cfg(unix)]
    {
        unix::disk_used_kib(path)
    }
    #[cfg(windows)]
    {
        windows::disk_used_kib(path)
    }
}

/// Samples GPU busy percentage and memory in use across host GPUs.
pub fn sample_gpu(state: &mut GpuSamplerState) -> Option<GpuUsage> {
    #[cfg(unix)]
    {
        unix::sample_gpu(state)
    }
    #[cfg(windows)]
    {
        let _ = state;
        sample_nvidia_smi()
    }
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn sample_nvidia_smi() -> Option<GpuUsage> {
    acacia_fs::find_executable("nvidia-smi")?;
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,memory.used",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parsers::parse_nvidia_smi(&String::from_utf8_lossy(&output.stdout))
}

/// Collects a full host telemetry snapshot for a profiling tick.
pub fn sample_host(disk_path: &Path, gpu_state: &mut GpuSamplerState) -> Result<HostSnapshot, String> {
    Ok(HostSnapshot {
        memory: host_memory()?,
        disk_used_kib: disk_used_kib(disk_path)?,
        load_average_1m: host_load_average_1m(),
        gpu: sample_gpu(gpu_state),
    })
}

/// Installs an interrupt flag for SIGINT (Ctrl-C on Windows) without altering SIGTERM.
pub fn install_sigint_flag(flag: Arc<AtomicBool>) -> Result<(), String> {
    #[cfg(unix)]
    {
        unix::install_sigint_flag(flag)
    }
    #[cfg(windows)]
    {
        windows::install_sigint_flag(flag)
    }
}

/// Spawns `command`, publishes its PID into `child_pid_out`, and waits for completion while
/// collecting the child tree's exact CPU time in seconds.
pub fn spawn_and_wait_with_cpu_seconds(
    command: &mut Command,
    child_pid_out: &AtomicU32,
    interrupted: &AtomicBool,
) -> Result<ChildWaitResult, String> {
    #[cfg(unix)]
    {
        unix::spawn_and_wait_with_cpu_seconds(command, child_pid_out, interrupted)
    }
    #[cfg(windows)]
    {
        windows::spawn_and_wait_with_cpu_seconds(command, child_pid_out, interrupted)
    }
}

#[cfg(test)]
#[path = "../tests/host_telemetry/mod.rs"]
mod tests;
