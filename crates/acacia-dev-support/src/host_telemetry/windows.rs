//! Windows host telemetry via ToolHelp/PSAPI/NT/GlobalMemoryStatusEx/JobObjects.

use std::{
    ffi::OsStr,
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    path::Path,
    process::Command,
    sync::{
        Arc, Once, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH,
        STATUS_SUCCESS, UNICODE_STRING,
    },
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Console::{CTRL_C_EVENT, SetConsoleCtrlHandler},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
            JobObjectBasicAccountingInformation, QueryInformationJobObject,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

use super::{ChildWaitResult, HostMemory, HostTelemetryError, ProcessSample};

static CTRL_C_FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static CTRL_C_INSTALL: Once = Once::new();
static CTRL_C_ERROR: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn handle_ctrl_event(ctrl_type: u32) -> windows_sys::core::BOOL {
    if ctrl_type == CTRL_C_EVENT {
        if let Some(flag) = CTRL_C_FLAG.get() {
            flag.store(true, Ordering::SeqCst);
        }
        return 1;
    }
    0
}

pub(super) fn install_sigint_flag(flag: Arc<AtomicBool>) -> Result<(), HostTelemetryError> {
    let _ = CTRL_C_FLAG.set(flag);
    CTRL_C_INSTALL.call_once(|| {
        // SAFETY: `handle_ctrl_event` matches `PHANDLER_ROUTINE` and only updates an atomic flag.
        let ok = unsafe { SetConsoleCtrlHandler(Some(handle_ctrl_event), 1) };
        if ok == 0 {
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(1);
            CTRL_C_ERROR.store(code as u32, Ordering::SeqCst);
        }
    });
    let error = CTRL_C_ERROR.load(Ordering::SeqCst);
    if error == 0 {
        Ok(())
    } else {
        Err(HostTelemetryError::InstallSignalHandler {
            label: "install console Ctrl-C handler",
            source: std::io::Error::from_raw_os_error(error as i32),
        })
    }
}

pub(super) fn spawn_and_wait_with_cpu_seconds(
    command: &mut Command,
    child_pid_out: &AtomicU32,
    _interrupted: &AtomicBool,
) -> Result<ChildWaitResult, HostTelemetryError> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command.spawn().map_err(|source| HostTelemetryError::Spawn {
        command: program,
        source,
    })?;
    child_pid_out.store(child.id(), Ordering::Release);
    let job = AccountingJob::attach(child.as_raw_handle() as HANDLE);
    let status = child
        .wait()
        .map_err(|source| HostTelemetryError::WaitChild { pid: None, source })?;
    let cpu_seconds = job
        .as_ref()
        .and_then(|j| j.cpu_seconds())
        .or_else(|| process_cpu_seconds(child.as_raw_handle() as HANDLE))
        .unwrap_or(0.0);
    Ok(ChildWaitResult { status, cpu_seconds })
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: `self.0` is an open handle owned exclusively by this wrapper.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct AccountingJob(OwnedHandle);

impl AccountingJob {
    fn attach(process_handle: HANDLE) -> Option<Self> {
        // SAFETY: Null security attributes and unnamed job object are valid documented inputs.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let job = Self(OwnedHandle(handle));
        // SAFETY: `job.0.0` is an open job object and `process_handle` is the live child handle.
        let assigned = unsafe { AssignProcessToJobObject(job.0.0, process_handle) };
        if assigned == 0 { None } else { Some(job) }
    }

    fn cpu_seconds(&self) -> Option<f64> {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `self.0.0` is a valid job handle and `info` is a stack struct with exact size.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0.0,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let total_100ns = (info.TotalUserTime.max(0) as u64).saturating_add(info.TotalKernelTime.max(0) as u64);
        Some(total_100ns as f64 * 1e-7)
    }
}

pub(super) fn sample_processes() -> Result<Vec<ProcessSample>, HostTelemetryError> {
    // SAFETY: `TH32CS_SNAPPROCESS` with pid 0 snapshots all processes in the system.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE || raw.is_null() {
        return Err(HostTelemetryError::SystemCall {
            api: "CreateToolhelp32Snapshot",
            source: std::io::Error::last_os_error(),
        });
    }
    let snapshot = OwnedHandle(raw);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: `snapshot.0` is a valid snapshot handle and `entry.dwSize` is initialized.
    if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
        return Ok(Vec::new());
    }
    let mut samples = Vec::new();
    loop {
        let pid = entry.th32ProcessID;
        let ppid = entry.th32ParentProcessID;
        let exe_fallback = utf16_cstr(&entry.szExeFile);
        if pid != 0 {
            samples.push(inspect_process(pid, ppid, exe_fallback));
        }
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: `snapshot.0` remains open and `entry.dwSize` was reset above.
        if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
            break;
        }
    }
    Ok(samples)
}

fn inspect_process(pid: u32, ppid: u32, exe_fallback: String) -> ProcessSample {
    // SAFETY: `OpenProcess` takes an access mask, inherit flag, and PID; null indicates failure.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return ProcessSample {
            pid,
            ppid,
            rss_kib: 0,
            cpu_seconds: 0.0,
            exe_name: exe_fallback.clone(),
            command: exe_fallback,
        };
    }
    let handle = OwnedHandle(raw);
    let rss_kib = process_rss_kib(handle.0).unwrap_or(0);
    let cpu_seconds = process_cpu_seconds(handle.0).unwrap_or(0.0);
    let command = process_command_line(handle.0)
        .or_else(|| process_image_name(handle.0))
        .unwrap_or_else(|| exe_fallback.clone());
    let exe_name = if command.is_empty() {
        exe_fallback
    } else {
        super::exe_basename(&command)
    };
    ProcessSample {
        pid,
        ppid,
        rss_kib,
        cpu_seconds,
        command,
        exe_name,
    }
}

fn process_rss_kib(handle: HANDLE) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: `handle` is open with query access and `counters.cb` equals the struct size.
    let ok = unsafe { GetProcessMemoryInfo(handle, &mut counters, counters.cb) };
    (ok != 0).then_some((counters.WorkingSetSize as u64) / 1024)
}

fn process_cpu_seconds(handle: HANDLE) -> Option<f64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `handle` is open with query access and all four `FILETIME` pointers are stack locals.
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    let kernel_100ns = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
    let user_100ns = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);
    Some(kernel_100ns.saturating_add(user_100ns) as f64 * 1e-7)
}

fn process_command_line(handle: HANDLE) -> Option<String> {
    let mut buf_u64 = vec![0u64; 512];
    let mut needed: u32 = 0;
    loop {
        let byte_len = (buf_u64.len() * std::mem::size_of::<u64>()) as u32;
        // SAFETY: `buf_u64` is 8-byte aligned (matching `UNICODE_STRING`) and `byte_len` matches
        // its allocation size.
        let status = unsafe {
            NtQueryInformationProcess(
                handle,
                ProcessCommandLineInformation,
                buf_u64.as_mut_ptr().cast(),
                byte_len,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH || status == STATUS_BUFFER_TOO_SMALL {
            let needed_u64 = (needed as usize).div_ceil(std::mem::size_of::<u64>());
            if needed_u64 <= buf_u64.len() || needed_u64 > 1024 * 1024 {
                return None;
            }
            buf_u64.resize(needed_u64, 0);
            continue;
        }
        if status != STATUS_SUCCESS {
            return None;
        }
        if byte_len < std::mem::size_of::<UNICODE_STRING>() as u32 {
            return None;
        }
        // SAFETY: `status == STATUS_SUCCESS`, `buf_u64` is aligned and at least `UNICODE_STRING` bytes.
        let ustr = unsafe { &*(buf_u64.as_ptr() as *const UNICODE_STRING) };
        if ustr.Length == 0 || ustr.Buffer.is_null() {
            return None;
        }
        let base = buf_u64.as_ptr() as usize;
        let end = base + buf_u64.len() * std::mem::size_of::<u64>();
        let ptr = ustr.Buffer as usize;
        let len_bytes = ustr.Length as usize;
        if ptr < base || ptr.checked_add(len_bytes).is_none_or(|e| e > end) {
            return None;
        }
        // SAFETY: `ustr.Buffer` points inside `buf_u64` and `len_bytes` fits within `buf_u64`.
        let slice = unsafe { std::slice::from_raw_parts(ustr.Buffer, len_bytes / 2) };
        return Some(String::from_utf16_lossy(slice));
    }
}

fn process_image_name(handle: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `handle` is open and `buf` holds `len` UTF-16 code units.
    let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn utf16_cstr(buf: &[u16]) -> String {
    let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub(super) fn host_memory() -> Result<HostMemory, HostTelemetryError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status.dwLength` is set to the exact size of `MEMORYSTATUSEX`.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return Err(HostTelemetryError::SystemCall {
            api: "GlobalMemoryStatusEx",
            source: std::io::Error::last_os_error(),
        });
    }
    let total_kib = status.ullTotalPhys / 1024;
    let avail_kib = status.ullAvailPhys / 1024;
    Ok(HostMemory {
        total_kib,
        used_kib: total_kib.saturating_sub(avail_kib),
    })
}

pub(super) fn disk_used_kib(path: &Path) -> Result<u64, HostTelemetryError> {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            probe = Path::new(".").to_path_buf();
            break;
        }
    }
    let wide = OsStr::new(&probe)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut avail: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    // SAFETY: `wide` is NUL-terminated UTF-16 and the three output pointers are stack locals.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    if ok == 0 {
        return Err(HostTelemetryError::StatFs {
            api: "GetDiskFreeSpaceExW",
            path: probe,
            source: std::io::Error::last_os_error(),
        });
    }
    Ok(total.saturating_sub(free) / 1024)
}
