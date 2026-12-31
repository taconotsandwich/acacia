use std::{
    os::windows::{io::AsRawHandle, process::CommandExt as _},
    process::{Child, Command},
};

use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE,
            INVALID_HANDLE_VALUE, UNICODE_STRING, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
                TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_LIMIT_INFORMATION,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
                JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
                TerminateJobObject,
            },
            Threading::{
                CREATE_SUSPENDED, OpenProcess, OpenThread, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                ResumeThread, THREAD_SUSPEND_RESUME, WaitForSingleObject,
            },
        },
    },
};

use crate::ProcessContainmentGuarantee;

#[cfg(test)]
#[path = "tests/windows.rs"]
mod tests;

pub(super) const GUARANTEE: ProcessContainmentGuarantee = ProcessContainmentGuarantee::CompleteDescendantTree;

pub(super) fn process_is_running(pid: u32) -> std::io::Result<bool> {
    // SAFETY: OpenProcess takes an access mask, an inheritance flag and a PID;
    // null indicates failure and is checked before taking ownership.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        let error = std::io::Error::last_os_error();
        return match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_INVALID_PARAMETER) => Ok(false),
            Some(ERROR_ACCESS_DENIED) => Ok(true),
            _ => Err(error),
        };
    }
    let handle = OwnedHandle { raw };
    // SAFETY: handle owns the open process handle with SYNCHRONIZE access.
    match unsafe { WaitForSingleObject(handle.raw(), 0) } {
        WAIT_TIMEOUT => Ok(true),
        WAIT_OBJECT_0 => Ok(false),
        _ => Err(std::io::Error::last_os_error()),
    }
}

pub(super) fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_SUSPENDED);
}

pub(super) fn resume_prepared(child: &Child) -> std::io::Result<()> {
    let thread_id = prepared_thread_id(child.id())?;
    let thread = OwnedHandle::open_thread(thread_id)?;
    // SAFETY: `thread` is an OwnedHandle that OpenThread returned non-null with
    // THREAD_SUSPEND_RESUME access, and it stays open until it drops at the end of this function.
    let previous_suspend_count = unsafe { ResumeThread(thread.raw()) };
    match previous_suspend_count {
        u32::MAX => Err(contextual_error(
            "resume suspended process root",
            std::io::Error::last_os_error(),
        )),
        1 => Ok(()),
        unexpected => Err(std::io::Error::other(format!(
            "suspended process root had unexpected primary-thread suspend count {unexpected}"
        ))),
    }
}

pub(super) fn child_has_exited(child: &mut Child) -> std::io::Result<bool> {
    // SAFETY: `child.as_raw_handle()` is the process handle that `child` owns and keeps open for as
    // long as it is borrowed here; it carries SYNCHRONIZE access because CreateProcessW returns a
    // PROCESS_ALL_ACCESS handle.
    let result = unsafe { WaitForSingleObject(child.as_raw_handle().cast(), 0) };
    match result {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        WAIT_FAILED => Err(std::io::Error::last_os_error()),
        unexpected => Err(std::io::Error::other(format!(
            "unexpected process wait result {unexpected}"
        ))),
    }
}

fn prepared_thread_id(process_id: u32) -> std::io::Result<u32> {
    let snapshot = OwnedHandle::thread_snapshot()?;
    let mut entry = THREADENTRY32 {
        dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: `snapshot` is an open toolhelp snapshot handle owned for this whole function, and
    // `entry` is a live, writable THREADENTRY32 whose dwSize was set to its size above.
    let first = unsafe { Thread32First(snapshot.raw(), &mut entry) };
    if first == 0 {
        return Err(contextual_error(
            "enumerate the first suspended process thread",
            std::io::Error::last_os_error(),
        ));
    }

    let mut matching_thread = None;
    loop {
        validate_thread_entry_size(entry.dwSize)?;
        if entry.th32OwnerProcessID == process_id {
            if let Some(existing) = matching_thread {
                return Err(std::io::Error::other(format!(
                    "suspended process root {process_id} has multiple threads \
                     ({existing} and {}) before resume",
                    entry.th32ThreadID
                )));
            }
            matching_thread = Some(entry.th32ThreadID);
        }

        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        // SAFETY: `snapshot` is still the open snapshot handle owned by this function, and `entry`
        // is the same live THREADENTRY32 with dwSize reset to its size on the previous line.
        let next = unsafe { Thread32Next(snapshot.raw(), &mut entry) };
        if next != 0 {
            continue;
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
            break;
        }
        return Err(contextual_error("enumerate suspended process threads", error));
    }

    matching_thread.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("suspended process root {process_id} has no discoverable primary thread"),
        )
    })
}

fn validate_thread_entry_size(size: u32) -> std::io::Result<()> {
    let owner_field_end = std::mem::offset_of!(THREADENTRY32, th32OwnerProcessID) + std::mem::size_of::<u32>();
    if usize::try_from(size).is_ok_and(|size| size >= owner_field_end) {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "thread snapshot entry contained {size} bytes; \
                 {owner_field_end} bytes are required to identify its owner"
            ),
        ))
    }
}

fn contextual_error(context: &str, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(error.kind(), format!("{context}: {error}"))
}

#[derive(Debug)]
struct OwnedHandle {
    raw: HANDLE,
}

impl OwnedHandle {
    fn thread_snapshot() -> std::io::Result<Self> {
        // SAFETY: CreateToolhelp32Snapshot takes no pointers; TH32CS_SNAPTHREAD with process id 0
        // snapshots every thread in the system.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            Err(contextual_error(
                "snapshot suspended process threads",
                std::io::Error::last_os_error(),
            ))
        } else {
            Ok(Self { raw })
        }
    }

    fn process_snapshot() -> std::io::Result<Self> {
        // SAFETY: CreateToolhelp32Snapshot takes no pointers; TH32CS_SNAPPROCESS with process id 0
        // snapshots every process in the system.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            Err(contextual_error("snapshot processes", std::io::Error::last_os_error()))
        } else {
            Ok(Self { raw })
        }
    }

    fn open_process_query(process_id: u32) -> Option<Self> {
        // SAFETY: OpenProcess takes an access mask, an inherit flag, and a PID; null indicates
        // failure and is checked before taking ownership.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
        (!raw.is_null()).then_some(Self { raw })
    }

    fn open_thread(thread_id: u32) -> std::io::Result<Self> {
        // SAFETY: OpenThread takes no pointers, only an access mask, an inherit flag, and a thread
        // id; an unknown id makes it return null, which is checked below.
        let raw = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, thread_id) };
        if raw.is_null() {
            Err(contextual_error(
                "open suspended process primary thread",
                std::io::Error::last_os_error(),
            ))
        } else {
            Ok(Self { raw })
        }
    }

    const fn raw(&self) -> HANDLE {
        self.raw
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: `self.raw` is the non-null, non-INVALID_HANDLE_VALUE handle this OwnedHandle was
        // built from; nothing else closes it, and drop runs once, so it is closed exactly once.
        unsafe {
            CloseHandle(self.raw);
        }
    }
}

/// A process of a job, as an error names it.
struct Member {
    pid: u32,
    parent: u32,
    exe: String,
    command_line: Option<String>,
}

impl std::fmt::Display for Member {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "pid={} ppid={} exe={} cmd={}",
            self.pid,
            self.parent,
            self.exe,
            self.command_line.as_deref().unwrap_or("<unavailable>")
        )
    }
}

#[derive(Debug)]
pub(super) struct Job {
    handle: isize,
}

impl Job {
    pub(super) fn attach(child: &Child) -> std::io::Result<Self> {
        // SAFETY: Null security attributes and a null name are both documented inputs to
        // CreateJobObjectW, giving an unnamed job with the default security descriptor.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `handle` is the job handle CreateJobObjectW returned non-null above, `limits` is
        // a live JOBOBJECT_EXTENDED_LIMIT_INFORMATION on this stack frame, and its exact size is
        // passed so the call reads only that struct.
        let configured = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if configured == 0 {
            let error = std::io::Error::last_os_error();
            // SAFETY: `handle` is the job handle created above that no Job owns yet, so this error
            // path is the only place that closes it.
            unsafe {
                CloseHandle(handle);
            }
            return Err(error);
        }
        // SAFETY: `handle` is the open job created above, and `child.as_raw_handle()` is the
        // process handle that `child` owns and keeps open for this borrow, with the
        // PROCESS_SET_QUOTA and PROCESS_TERMINATE access that CreateProcessW grants.
        let assigned = unsafe { AssignProcessToJobObject(handle, child.as_raw_handle().cast()) };
        if assigned == 0 {
            let error = std::io::Error::last_os_error();
            // SAFETY: `handle` is the job handle created above that no Job owns yet, so this error
            // path is the only place that closes it.
            unsafe {
                CloseHandle(handle);
            }
            return Err(error);
        }
        Ok(Self {
            handle: handle as isize,
        })
    }

    pub(super) fn terminate(&self) -> std::io::Result<()> {
        // SAFETY: `self.handle` holds the job handle that `attach` created non-null and only Drop
        // closes, so it is open for the whole `&self` borrow.
        let terminated = unsafe { TerminateJobObject(self.handle as HANDLE, 1) };
        if terminated == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn is_empty(&self) -> std::io::Result<bool> {
        self.active_processes().map(|active| active == 0)
    }

    fn active_processes(&self) -> std::io::Result<u32> {
        let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: `self.handle` is the open job handle this Job owns, `accounting` is a live,
        // writable JOBOBJECT_BASIC_ACCOUNTING_INFORMATION on this stack frame whose exact size is
        // passed, and a null return-length pointer is allowed.
        let queried = unsafe {
            QueryInformationJobObject(
                self.handle as HANDLE,
                JobObjectBasicAccountingInformation,
                (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(accounting.ActiveProcesses)
        }
    }

    /// Whether every process of the job is one of `programs`. File names on
    /// Windows do not tell case apart.
    pub(super) fn holds_only(&self, programs: &[&str]) -> bool {
        let Ok(members) = self.members() else {
            return false;
        };
        // A process that refuses to be opened is missing from the members, and
        // the job still counts it.
        let every_process_is_known = self
            .active_processes()
            .is_ok_and(|active| usize::try_from(active).is_ok_and(|active| active <= members.len()));
        every_process_is_known
            && members
                .iter()
                .all(|member| programs.iter().any(|program| member.exe.eq_ignore_ascii_case(program)))
    }

    pub(super) fn describe_remaining(&self) -> String {
        match self.members() {
            Ok(members) if members.is_empty() => "none".to_owned(),
            Ok(members) => members.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
            Err(error) => error.to_string(),
        }
    }

    /// The running processes of the job that can be opened, by process id.
    fn members(&self) -> std::io::Result<Vec<Member>> {
        let snapshot = OwnedHandle::process_snapshot()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: `snapshot` is an open toolhelp process snapshot handle owned for this function,
        // and `entry` is a live, writable PROCESSENTRY32W with dwSize initialized to its size.
        let mut has_entry = unsafe { Process32FirstW(snapshot.raw(), &mut entry) } != 0;
        if !has_entry {
            return Err(contextual_error("enumerate processes", std::io::Error::last_os_error()));
        }
        let mut members = Vec::new();
        while has_entry {
            let pid = entry.th32ProcessID;
            if pid != 0
                && let Some(process) = OwnedHandle::open_process_query(pid)
                && self.contains_process(process.raw())
            {
                members.push(Member {
                    pid,
                    parent: entry.th32ParentProcessID,
                    exe: wide_c_string(&entry.szExeFile),
                    command_line: query_process_command_line(process.raw()),
                });
            }
            entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            // SAFETY: `snapshot` remains open for this function, and `entry` is a live, writable
            // PROCESSENTRY32W with dwSize reset to its size.
            has_entry = unsafe { Process32NextW(snapshot.raw(), &mut entry) } != 0;
        }
        members.sort_by_key(|member| member.pid);
        Ok(members)
    }

    fn contains_process(&self, process: HANDLE) -> bool {
        let mut contained = 0;
        // SAFETY: `process` is a live process handle opened with PROCESS_QUERY_LIMITED_INFORMATION,
        // `self.handle` is this Job's open job handle, and `contained` is a writable BOOL on stack.
        let ok = unsafe { IsProcessInJob(process, self.handle as HANDLE, &mut contained) };
        ok != 0 && contained != 0
    }
}

fn wide_c_string(units: &[u16]) -> String {
    let len = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..len])
}

fn query_process_command_line(process: HANDLE) -> Option<String> {
    const MAX_COMMAND_LINE_BYTES: usize = 1_048_576;

    let mut needed: u32 = 0;
    // SAFETY: `process` is a live handle with PROCESS_QUERY_LIMITED_INFORMATION; a null output
    // buffer with zero length queries the required byte size into `needed`.
    let _ = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            std::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    let byte_len = usize::try_from(needed).ok()?;
    if !(std::mem::size_of::<UNICODE_STRING>()..=MAX_COMMAND_LINE_BYTES).contains(&byte_len) {
        return None;
    }
    let mut storage = vec![0_u64; byte_len.div_ceil(std::mem::size_of::<u64>())];
    let cap_bytes = u32::try_from(storage.len() * std::mem::size_of::<u64>()).ok()?;
    // SAFETY: `process` is live, and `storage` is a writable, 8-byte-aligned allocation of
    // `cap_bytes` bytes that lives across the call and subsequent slice read.
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessCommandLineInformation,
            storage.as_mut_ptr().cast(),
            cap_bytes,
            &mut needed,
        )
    };
    if status < 0 {
        return None;
    }
    // SAFETY: `storage` is non-empty (`byte_len >= size_of::<UNICODE_STRING>()`) and `u64`
    // alignment (8) satisfies `UNICODE_STRING`'s alignment on 32-bit and 64-bit Windows.
    let header = unsafe { &*storage.as_ptr().cast::<UNICODE_STRING>() };
    let byte_count = usize::from(header.Length);
    let unit_size = std::mem::size_of::<u16>();
    let buffer: *const u16 = header.Buffer;
    if byte_count == 0 || !byte_count.is_multiple_of(unit_size) || buffer.is_null() || !buffer.is_aligned() {
        return None;
    }
    let alloc_start = storage.as_ptr() as usize;
    let alloc_end = alloc_start.checked_add(storage.len() * std::mem::size_of::<u64>())?;
    let buf_start = buffer as usize;
    let buf_end = buf_start.checked_add(byte_count)?;
    if buf_start < alloc_start || buf_end > alloc_end {
        return None;
    }
    // SAFETY: `buffer` was verified non-null, `u16`-aligned, and wholly within `storage` for
    // `byte_count / 2` UTF-16 code units initialized by `NtQueryInformationProcess`.
    let wide = unsafe { std::slice::from_raw_parts(buffer, byte_count / unit_size) };
    let rendered = String::from_utf16_lossy(wide).trim().to_owned();
    (!rendered.is_empty()).then_some(rendered)
}

impl Drop for Job {
    fn drop(&mut self) {
        // Closing a kill-on-close job gives its children a successful exit
        // code on Windows. Use the explicit failure status before closing it.
        let _ = self.terminate();
        // SAFETY: `self.handle` is the job handle that `attach` created and handed only to this
        // Job; drop runs once, so it is closed exactly once.
        unsafe {
            CloseHandle(self.handle as HANDLE);
        }
    }
}
