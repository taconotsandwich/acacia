//! Unix host telemetry and child process wait4 CPU accounting (Linux and macOS).

#[cfg(target_os = "linux")]
use std::{fs, time::Instant};
use std::{
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    sync::{
        Arc, Once, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use super::{ChildWaitResult, GpuSamplerState, GpuUsage, HostMemory, HostTelemetryError, ProcessSample, parsers};

static SIGINT_FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static SIGINT_INSTALL: Once = Once::new();
static SIGINT_ERROR: AtomicU32 = AtomicU32::new(0);

extern "C" fn handle_sigint(_signal: libc::c_int) {
    if let Some(flag) = SIGINT_FLAG.get() {
        flag.store(true, Ordering::SeqCst);
    }
}

pub(super) fn install_sigint_flag(flag: Arc<AtomicBool>) -> Result<(), HostTelemetryError> {
    let _ = SIGINT_FLAG.set(flag);
    SIGINT_INSTALL.call_once(|| {
        // SAFETY: `sigaction` is zero-initialized POD, `sigemptyset` initializes `sa_mask` on the
        // stack, and `handle_sigint` only performs an async-signal-safe atomic store.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handle_sigint as *const () as usize;
            libc::sigemptyset(&mut action.sa_mask);
            action.sa_flags = libc::SA_RESTART;
            if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
                let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(1);
                SIGINT_ERROR.store(code as u32, Ordering::SeqCst);
            }
        }
    });
    let error = SIGINT_ERROR.load(Ordering::SeqCst);
    if error == 0 {
        Ok(())
    } else {
        Err(HostTelemetryError::InstallSignalHandler {
            label: "install SIGINT handler",
            source: std::io::Error::from_raw_os_error(error as i32),
        })
    }
}

pub(super) fn spawn_and_wait_with_cpu_seconds(
    command: &mut Command,
    child_pid_out: &AtomicU32,
    _interrupted: &AtomicBool,
) -> Result<ChildWaitResult, HostTelemetryError> {
    use std::os::unix::process::ExitStatusExt;

    let program = command.get_program().to_string_lossy().into_owned();
    let child = command.spawn().map_err(|source| HostTelemetryError::Spawn {
        command: program,
        source,
    })?;
    let raw_pid = child.id();
    child_pid_out.store(raw_pid, Ordering::Release);
    let pid = raw_pid as libc::pid_t;
    let mut status: libc::c_int = 0;
    // SAFETY: `libc::rusage` is C POD zeroed on the stack.
    let mut rusage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `pid` is the live child owned by `child`; `status` and `rusage` point to
        // writable stack allocations.
        let waited = unsafe { libc::wait4(pid, &mut status, 0, &mut rusage) };
        if waited < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(HostTelemetryError::WaitChild {
                pid: Some(raw_pid),
                source: err,
            });
        }
        break;
    }
    drop(child);
    let cpu_seconds = timeval_seconds(rusage.ru_utime) + timeval_seconds(rusage.ru_stime);
    Ok(ChildWaitResult {
        status: ExitStatus::from_raw(status),
        cpu_seconds,
    })
}

fn timeval_seconds(tv: libc::timeval) -> f64 {
    tv.tv_sec as f64 + (tv.tv_usec as f64 / 1_000_000.0)
}

#[cfg(target_os = "linux")]
pub(super) fn sample_processes(_profile_dir: Option<&Path>) -> Result<Vec<ProcessSample>, HostTelemetryError> {
    // SAFETY: `sysconf` with `_SC_CLK_TCK` / `_SC_PAGESIZE` reads immutable kernel constants.
    let (ticks_raw, page_raw) = unsafe { (libc::sysconf(libc::_SC_CLK_TCK), libc::sysconf(libc::_SC_PAGESIZE)) };
    let ticks_per_sec = if ticks_raw > 0 { ticks_raw as f64 } else { 100.0 };
    let page_size = if page_raw > 0 { page_raw as u64 } else { 4096 };
    let entries = fs::read_dir("/proc").map_err(|source| HostTelemetryError::ReadPath { path: "/proc", source })?;
    let mut samples = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let proc_dir = entry.path();
        let Ok(stat) = fs::read_to_string(proc_dir.join("stat")) else {
            continue;
        };
        let Some((ppid, cpu_seconds, comm)) = parsers::parse_proc_stat(&stat, ticks_per_sec) else {
            continue;
        };
        let rss_kib = fs::read_to_string(proc_dir.join("statm"))
            .ok()
            .and_then(|statm| parsers::parse_proc_statm_kib(&statm, page_size))
            .unwrap_or(0);
        let command = fs::read(proc_dir.join("cmdline"))
            .ok()
            .and_then(|bytes| parsers::parse_proc_cmdline(&bytes))
            .unwrap_or_else(|| comm.clone());
        let exe_name = super::exe_basename(&command);
        samples.push(ProcessSample {
            pid,
            ppid,
            rss_kib,
            cpu_seconds,
            command,
            exe_name,
        });
    }
    Ok(samples)
}

#[cfg(target_os = "macos")]
pub(super) fn sample_processes(profile_dir: Option<&Path>) -> Result<Vec<ProcessSample>, HostTelemetryError> {
    let mut command = Command::new("ps");
    command.args(["-A", "-ww", "-o", "pid=,ppid=,rss=,time=,command="]);
    if let Some(dir) = profile_dir {
        command.env("ACACIA_PROFILE", dir);
    }
    let output = command.output().map_err(|source| HostTelemetryError::Spawn {
        command: "ps".to_owned(),
        source,
    })?;
    if !output.status.success() {
        return Err(HostTelemetryError::NonZeroExit {
            command: "ps".to_owned(),
            status: output.status,
        });
    }
    Ok(parsers::parse_ps_output(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn sample_processes(_profile_dir: Option<&Path>) -> Result<Vec<ProcessSample>, HostTelemetryError> {
    Err(HostTelemetryError::UnsupportedPlatform {
        operation: "process sampling",
    })
}

#[cfg(target_os = "linux")]
pub(super) fn host_memory() -> Result<HostMemory, HostTelemetryError> {
    let content = fs::read_to_string("/proc/meminfo").map_err(|source| HostTelemetryError::ReadPath {
        path: "/proc/meminfo",
        source,
    })?;
    parsers::parse_proc_meminfo(&content).ok_or_else(|| HostTelemetryError::ParseOutput {
        target: "/proc/meminfo".to_owned(),
    })
}

#[cfg(target_os = "macos")]
pub(super) fn host_memory() -> Result<HostMemory, HostTelemetryError> {
    let total_out = Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .map_err(|source| HostTelemetryError::Spawn {
            command: "sysctl hw.memsize".to_owned(),
            source,
        })?;
    if !total_out.status.success() {
        return Err(HostTelemetryError::NonZeroExit {
            command: "sysctl hw.memsize".to_owned(),
            status: total_out.status,
        });
    }
    let total_bytes = String::from_utf8_lossy(&total_out.stdout)
        .trim()
        .parse::<u64>()
        .map_err(|source| HostTelemetryError::ParseInt {
            target: "hw.memsize",
            source,
        })?;
    let vm_out = Command::new("vm_stat")
        .output()
        .map_err(|source| HostTelemetryError::Spawn {
            command: "vm_stat".to_owned(),
            source,
        })?;
    if !vm_out.status.success() {
        return Err(HostTelemetryError::NonZeroExit {
            command: "vm_stat".to_owned(),
            status: vm_out.status,
        });
    }
    let used_kib = parsers::parse_vm_stat(&String::from_utf8_lossy(&vm_out.stdout)).ok_or_else(|| {
        HostTelemetryError::ParseOutput {
            target: "vm_stat output".to_owned(),
        }
    })?;
    Ok(HostMemory {
        total_kib: total_bytes / 1024,
        used_kib,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn host_memory() -> Result<HostMemory, HostTelemetryError> {
    Err(HostTelemetryError::UnsupportedPlatform {
        operation: "host memory sampling",
    })
}

#[cfg(target_os = "linux")]
pub(super) fn host_load_average_1m() -> Option<f64> {
    fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|content| parsers::parse_proc_loadavg(&content))
}

#[cfg(target_os = "macos")]
pub(super) fn host_load_average_1m() -> Option<f64> {
    let output = Command::new("sysctl").args(["-n", "vm.loadavg"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    parsers::parse_sysctl_loadavg(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn host_load_average_1m() -> Option<f64> {
    None
}

#[cfg(target_os = "linux")]
pub(super) fn disk_used_kib(path: &Path) -> Result<u64, HostTelemetryError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let probe = existing_ancestor(path);
    let c_path = CString::new(probe.as_os_str().as_bytes()).map_err(|source| HostTelemetryError::EncodePath {
        path: probe.clone(),
        source,
    })?;
    // SAFETY: `statvfs` is a plain C POD struct initialized to zero.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated path and `stat` is writable stack memory.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(HostTelemetryError::StatFs {
            api: "statvfs",
            path: probe,
            source: std::io::Error::last_os_error(),
        });
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize as u128
    } else {
        stat.f_bsize as u128
    };
    let used_blocks = (stat.f_blocks as u128).saturating_sub(stat.f_bfree as u128);
    Ok(((used_blocks * frsize) / 1024) as u64)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn disk_used_kib(path: &Path) -> Result<u64, HostTelemetryError> {
    let probe = existing_ancestor(path);
    let output = Command::new("df")
        .arg("-Pk")
        .arg(&probe)
        .output()
        .map_err(|source| HostTelemetryError::Spawn {
            command: format!("df -Pk {}", probe.display()),
            source,
        })?;
    if !output.status.success() {
        return Err(HostTelemetryError::NonZeroExit {
            command: format!("df -Pk {}", probe.display()),
            status: output.status,
        });
    }
    parsers::parse_df_pk(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| HostTelemetryError::ParseOutput {
        target: format!("df -Pk output for {}", probe.display()),
    })
}

fn existing_ancestor(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    while !current.exists() {
        if !current.pop() {
            return PathBuf::from(".");
        }
    }
    current
}

#[cfg(target_os = "macos")]
pub(super) fn sample_gpu(_state: &mut GpuSamplerState) -> Option<GpuUsage> {
    let output = Command::new("ioreg")
        .args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parsers::parse_ioreg_io_accelerator(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(target_os = "linux")]
pub(super) fn sample_gpu(state: &mut GpuSamplerState) -> Option<GpuUsage> {
    let mut seen = false;
    let mut max_busy = 0u32;
    let mut mem_kib_sum = 0u64;

    if let Some(drm) = sample_linux_drm_sysfs(Path::new("/sys/class/drm"), state) {
        seen = true;
        max_busy = max_busy.max(drm.busy_percent);
        mem_kib_sum = mem_kib_sum.saturating_add(drm.memory_used_kib);
    }
    if let Some(nvidia) = super::sample_nvidia_smi() {
        seen = true;
        max_busy = max_busy.max(nvidia.busy_percent);
        mem_kib_sum = mem_kib_sum.saturating_add(nvidia.memory_used_kib);
    }

    seen.then_some(GpuUsage {
        busy_percent: max_busy,
        memory_used_kib: mem_kib_sum,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn sample_gpu(_state: &mut GpuSamplerState) -> Option<GpuUsage> {
    None
}

#[cfg(target_os = "linux")]
pub(crate) fn sample_linux_drm_sysfs(drm_root: &Path, state: &mut GpuSamplerState) -> Option<GpuUsage> {
    let entries = fs::read_dir(drm_root).ok()?;
    let mut seen_busy = false;
    let mut max_busy = 0u32;
    let mut mem_bytes_sum = 0u64;
    let mut seen_mem = false;
    let now = Instant::now();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let card = entry.path();
        let device = card.join("device");

        // amdgpu and generic drm gpu_busy_percent
        if let Some(busy) = read_sysfs_u64(&device.join("gpu_busy_percent")) {
            seen_busy = true;
            max_busy = max_busy.max(busy.min(100) as u32);
        }
        // amdgpu VRAM
        if let Some(bytes) = read_sysfs_u64(&device.join("mem_info_vram_used")) {
            seen_mem = true;
            mem_bytes_sum = mem_bytes_sum.saturating_add(bytes);
        }
        // Intel i915 / xe VRAM
        for mem_file in intel_vram_paths(&device) {
            if let Some(bytes) = read_sysfs_u64(&mem_file) {
                seen_mem = true;
                mem_bytes_sum = mem_bytes_sum.saturating_add(bytes);
            }
        }
        // Intel i915 / xe RC6 / idle residency delta
        for idle_path in intel_idle_paths(&card, &device) {
            if let Some(busy) = sample_idle_residency(&idle_path, now, state) {
                seen_busy = true;
                max_busy = max_busy.max(busy);
            }
        }
    }

    (seen_busy || seen_mem).then_some(GpuUsage {
        busy_percent: max_busy,
        memory_used_kib: mem_bytes_sum / 1024,
    })
}

#[cfg(target_os = "linux")]
fn intel_vram_paths(device: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let lmem = device.join("lmem_used_bytes");
    if lmem.is_file() {
        paths.push(lmem);
    }
    let Ok(tiles) = fs::read_dir(device) else {
        return paths;
    };
    for tile in tiles.flatten() {
        if !tile.file_name().to_string_lossy().starts_with("tile") {
            continue;
        }
        let mem_dir = tile.path().join("memory");
        let Ok(mems) = fs::read_dir(&mem_dir) else {
            continue;
        };
        for mem in mems.flatten() {
            if mem.file_name().to_string_lossy().starts_with("vram") {
                let used = mem.path().join("used_bytes");
                if used.is_file() {
                    paths.push(used);
                }
            }
        }
    }
    paths
}

#[cfg(target_os = "linux")]
fn intel_idle_paths(card: &Path, device: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let legacy = card.join("power/rc6_residency_ms");
    if legacy.is_file() {
        paths.push(legacy);
    }
    if let Ok(gts) = fs::read_dir(card.join("gt")) {
        for gt in gts.flatten() {
            let rc6 = gt.path().join("rc6_residency_ms");
            if rc6.is_file() {
                paths.push(rc6);
            }
        }
    }
    if let Ok(tiles) = fs::read_dir(device) {
        for tile in tiles.flatten() {
            if !tile.file_name().to_string_lossy().starts_with("tile") {
                continue;
            }
            if let Ok(entries) = fs::read_dir(tile.path()) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with("gt") {
                        let idle = entry.path().join("gtidle/idle_residency_ms");
                        if idle.is_file() {
                            paths.push(idle);
                        }
                    }
                }
            }
        }
    }
    paths
}

#[cfg(target_os = "linux")]
fn sample_idle_residency(path: &Path, now: Instant, state: &mut GpuSamplerState) -> Option<u32> {
    let current = read_sysfs_u64(path)?;
    let previous = state.prev_idle_ms.insert(path.to_path_buf(), (now, current))?;
    let dt_ms = now.duration_since(previous.0).as_secs_f64() * 1000.0;
    if dt_ms <= 0.0 || current < previous.1 {
        return None;
    }
    let idle_fraction = ((current - previous.1) as f64 / dt_ms).clamp(0.0, 1.0);
    Some(((1.0 - idle_fraction) * 100.0).round() as u32)
}

#[cfg(target_os = "linux")]
fn read_sysfs_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}
