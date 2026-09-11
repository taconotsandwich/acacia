use std::{
    ffi::c_void,
    os::windows::{io::AsRawHandle, process::CommandExt as _},
    process::{Child, Command},
};

use crate::ProcessContainmentGuarantee;

#[cfg(test)]
#[path = "tests/windows.rs"]
mod tests;

pub(super) const GUARANTEE: ProcessContainmentGuarantee =
    ProcessContainmentGuarantee::CompleteDescendantTree;

const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
const JOB_OBJECT_BASIC_ACCOUNTING_INFORMATION_CLASS: i32 = 1;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
const THREAD_SUSPEND_RESUME: u32 = 0x0000_0002;
const ERROR_NO_MORE_FILES: i32 = 18;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const WAIT_FAILED: u32 = u32::MAX;
const RESUME_FAILED: u32 = u32::MAX;

type Handle = *mut c_void;

pub(super) fn prepare(command: &mut Command) {
    command.creation_flags(CREATE_SUSPENDED);
}

pub(super) fn resume_prepared(child: &Child) -> std::io::Result<()> {
    let thread_id = prepared_thread_id(child.id())?;
    let thread = OwnedHandle::open_thread(thread_id)?;
    let previous_suspend_count = unsafe { ResumeThread(thread.raw()) };
    match previous_suspend_count {
        RESUME_FAILED => Err(contextual_error(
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
    let mut entry = ThreadEntry32 {
        size: std::mem::size_of::<ThreadEntry32>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let first = unsafe { Thread32First(snapshot.raw(), &mut entry) };
    if first == 0 {
        return Err(contextual_error(
            "enumerate the first suspended process thread",
            std::io::Error::last_os_error(),
        ));
    }

    let mut matching_thread = None;
    loop {
        validate_thread_entry_size(entry.size)?;
        if entry.owner_process_id == process_id {
            if let Some(existing) = matching_thread {
                return Err(std::io::Error::other(format!(
                    "suspended process root {process_id} has multiple threads \
                     ({existing} and {}) before resume",
                    entry.thread_id
                )));
            }
            matching_thread = Some(entry.thread_id);
        }

        entry.size = std::mem::size_of::<ThreadEntry32>() as u32;
        let next = unsafe { Thread32Next(snapshot.raw(), &mut entry) };
        if next != 0 {
            continue;
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_NO_MORE_FILES) {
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
        std::mem::offset_of!(ThreadEntry32, owner_process_id) + std::mem::size_of::<u32>();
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
    raw: Handle,
}

impl OwnedHandle {
    fn thread_snapshot() -> std::io::Result<Self> {
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if raw as isize == -1 || raw.is_null() {
            Err(contextual_error(
                "snapshot suspended process threads",
                std::io::Error::last_os_error(),
            ))
        } else {
            Ok(Self { raw })
        }
    }

    fn open_thread(thread_id: u32) -> std::io::Result<Self> {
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

    const fn raw(&self) -> Handle {
        self.raw
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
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
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let mut limits = JobObjectExtendedLimitInformation {
            basic_limit_information: JobObjectBasicLimitInformation {
                limit_flags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..unsafe { std::mem::zeroed() }
            },
            ..unsafe { std::mem::zeroed() }
        };
        let configured = unsafe {
            SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&mut limits as *mut JobObjectExtendedLimitInformation).cast(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            )
        };
        if configured == 0 {
            let error = std::io::Error::last_os_error();
            unsafe {
                CloseHandle(handle);
            }
            return Err(error);
        }
        let assigned = unsafe { AssignProcessToJobObject(handle, child.as_raw_handle().cast()) };
        if assigned == 0 {
            let error = std::io::Error::last_os_error();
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
        let terminated = unsafe { TerminateJobObject(self.handle as Handle, 1) };
        if terminated == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn is_empty(&self) -> std::io::Result<bool> {
        let mut accounting = unsafe { std::mem::zeroed::<JobObjectBasicAccountingInformation>() };
        let queried = unsafe {
            QueryInformationJobObject(
                self.handle as Handle,
                JOB_OBJECT_BASIC_ACCOUNTING_INFORMATION_CLASS,
                (&mut accounting as *mut JobObjectBasicAccountingInformation).cast(),
                std::mem::size_of::<JobObjectBasicAccountingInformation>() as u32,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(accounting.active_processes == 0)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle as Handle);
        }
    }
}

#[repr(C)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
struct JobObjectBasicAccountingInformation {
    total_user_time: i64,
    total_kernel_time: i64,
    this_period_total_user_time: i64,
    this_period_total_kernel_time: i64,
    total_page_fault_count: u32,
    total_processes: u32,
    active_processes: u32,
    total_terminated_processes: u32,
}

#[repr(C)]
struct ThreadEntry32 {
    size: u32,
    usage_count: u32,
    thread_id: u32,
    owner_process_id: u32,
    base_priority: i32,
    priority_delta: i32,
    flags: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
    fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry32) -> i32;
    fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry32) -> i32;
    fn OpenThread(desired_access: u32, inherit_handle: i32, thread_id: u32) -> Handle;
    fn ResumeThread(thread: Handle) -> u32;
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(
        job: Handle,
        information_class: i32,
        information: *const c_void,
        information_length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
    fn QueryInformationJobObject(
        job: Handle,
        information_class: i32,
        information: *mut c_void,
        information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(object: Handle) -> i32;
}
