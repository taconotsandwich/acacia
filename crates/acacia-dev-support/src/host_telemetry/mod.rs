//! Cross-platform host telemetry, process-tree sampling, GPU probing, and child CPU accounting.

#[cfg(target_os = "linux")]
use std::{collections::HashMap, time::Instant};
use std::{
    fmt, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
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

#[derive(Debug)]
pub enum HostTelemetryError {
    InstallSignalHandler {
        label: &'static str,
        source: io::Error,
    },
    SpawnCommand {
        source: io::Error,
    },
    WaitChild {
        pid: Option<u32>,
        source: io::Error,
    },
    ReadPath {
        path: &'static str,
        source: io::Error,
    },
    RunCommand {
        command: String,
        source: io::Error,
    },
    CommandFailed {
        command: String,
        status: ExitStatus,
    },
    ParseOutput {
        target: String,
    },
    ParseInt {
        target: &'static str,
        source: std::num::ParseIntError,
    },
    UnsupportedPlatform {
        operation: &'static str,
    },
    EncodePath {
        path: PathBuf,
        source: std::ffi::NulError,
    },
    StatFs {
        api: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    SystemCall {
        api: &'static str,
        source: io::Error,
    },
}

impl fmt::Display for HostTelemetryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InstallSignalHandler { label, source } => write!(f, "{label}: {source}"),
            Self::SpawnCommand { source } => write!(f, "spawn profiled command: {source}"),
            Self::WaitChild { pid: Some(pid), source } => write!(f, "wait for child {pid}: {source}"),
            Self::WaitChild { pid: None, source } => write!(f, "wait for profiled command: {source}"),
            Self::ReadPath { path, source } => write!(f, "read {path}: {source}"),
            Self::RunCommand { command, source } => write!(f, "run {command}: {source}"),
            Self::CommandFailed { command, status } => write!(f, "{command} failed with {status}"),
            Self::ParseOutput { target } => write!(f, "parse {target}"),
            Self::ParseInt { target, source } => write!(f, "parse {target}: {source}"),
            Self::UnsupportedPlatform { operation } => {
                write!(f, "{operation} is unsupported on this Unix platform")
            }
            Self::EncodePath { path, source } => write!(f, "encode disk path {}: {source}", path.display()),
            Self::StatFs { api, path, source } => write!(f, "{api} {}: {source}", path.display()),
            Self::SystemCall { api, source } => write!(f, "{api}: {source}"),
        }
    }
}

impl std::error::Error for HostTelemetryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InstallSignalHandler { source, .. }
            | Self::SpawnCommand { source }
            | Self::WaitChild { source, .. }
            | Self::ReadPath { source, .. }
            | Self::RunCommand { source, .. }
            | Self::StatFs { source, .. }
            | Self::SystemCall { source, .. } => Some(source),
            Self::ParseInt { source, .. } => Some(source),
            Self::EncodePath { source, .. } => Some(source),
            Self::CommandFailed { .. } | Self::ParseOutput { .. } | Self::UnsupportedPlatform { .. } => None,
        }
    }
}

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
pub fn sample_processes() -> Result<Vec<ProcessSample>, HostTelemetryError> {
    sample_processes_with_profile_dir(None)
}

/// Samples every visible process on the host, passing `ACACIA_PROFILE` to helper probes on macOS.
pub fn sample_processes_with_profile_dir(profile_dir: Option<&Path>) -> Result<Vec<ProcessSample>, HostTelemetryError> {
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
pub fn host_memory() -> Result<HostMemory, HostTelemetryError> {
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
pub fn disk_used_kib(path: &Path) -> Result<u64, HostTelemetryError> {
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
pub fn sample_host(disk_path: &Path, gpu_state: &mut GpuSamplerState) -> Result<HostSnapshot, HostTelemetryError> {
    Ok(HostSnapshot {
        memory: host_memory()?,
        disk_used_kib: disk_used_kib(disk_path)?,
        load_average_1m: host_load_average_1m(),
        gpu: sample_gpu(gpu_state),
    })
}

/// Installs an interrupt flag for SIGINT (Ctrl-C on Windows) without altering SIGTERM.
pub fn install_sigint_flag(flag: Arc<AtomicBool>) -> Result<(), HostTelemetryError> {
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
) -> Result<ChildWaitResult, HostTelemetryError> {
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
