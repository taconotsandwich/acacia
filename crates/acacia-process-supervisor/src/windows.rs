use std::{
    os::windows::{io::AsRawHandle, process::CommandExt as _},
    process::{Child, Command},
};

use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_LIMIT_INFORMATION,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
            JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
            TerminateJobObject,
        },
        Threading::{
            CREATE_SUSPENDED, OpenProcess, OpenThread, PROCESS_SYNCHRONIZE, ResumeThread,
            THREAD_SUSPEND_RESUME, WaitForSingleObject,
        },
    },
};

use crate::ProcessContainmentGuarantee;

#[cfg(test)]
#[path = "tests/windows.rs"]
mod tests;

pub(super) const GUARANTEE: ProcessContainmentGuarantee =
    ProcessContainmentGuarantee::CompleteDescendantTree;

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
        return Err(contextual_error(
            "enumerate suspended process threads",
            error,
        ));
    }

    matching_thread.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("suspended process root {process_id} has no discoverable primary thread"),
        )
    })
}

fn validate_thread_entry_size(size: u32) -> std::io::Result<()> {
    let owner_field_end =
        std::mem::offset_of!(THREADENTRY32, th32OwnerProcessID) + std::mem::size_of::<u32>();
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
            Ok(accounting.ActiveProcesses == 0)
        }
    }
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
