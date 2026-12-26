use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        JobObjects::IsProcessInJob,
        Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, SuspendThread,
            TerminateProcess, WaitForSingleObject,
        },
    },
};

use super::{Job, child_has_exited, prepare, resume_prepared, validate_thread_entry_size};
use crate::{ProcessContainment, ProcessContainmentGuarantee, ProcessSpawnStage};

const HELPER_TEST: &str = "windows::tests::process_helper";
const HELPER_ROLE: &str = "ACACIA_WINDOWS_SUPERVISOR_ROLE";
const HELPER_DIRECTORY: &str = "ACACIA_WINDOWS_SUPERVISOR_DIRECTORY";
const TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

#[test]
#[ignore = "subprocess helper; invoked explicitly by the Windows behavior tests"]
fn process_helper() {
    let role = std::env::var(HELPER_ROLE).expect("helper role");
    if role == "immediate" {
        return;
    }
    let directory = PathBuf::from(std::env::var_os(HELPER_DIRECTORY).expect("helper directory"));
    let mut descendant = None;
    if role == "root" {
        let child = ChildGuard(helper_command("leaf", &directory).spawn().unwrap());
        wait_until(|| directory.join("leaf.ready").exists());
        fs::write(directory.join("root.pending"), child.0.id().to_string()).unwrap();
        fs::rename(directory.join("root.pending"), directory.join("root.ready")).unwrap();
        descendant = Some(child);
    } else {
        assert_eq!(role, "leaf");
        fs::write(directory.join("leaf.ready"), b"ready").unwrap();
    }
    // A broken containment implementation must not leave an unbounded helper.
    let deadline = Instant::now() + Duration::from_secs(30);
    while directory.exists() && Instant::now() < deadline {
        thread::sleep(POLL);
    }
    drop(descendant);
}

#[test]
fn prepared_child_only_runs_after_job_attachment_and_resume() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = helper_command("leaf", directory.path());
    prepare(&mut command);
    let mut child = ChildGuard(command.spawn().unwrap());

    thread::sleep(Duration::from_millis(100));
    assert!(!directory.path().join("leaf.ready").exists());
    assert!(!child_has_exited(&mut child.0).unwrap());
    let job = Job::attach(&child.0).unwrap();
    assert_in_job(child.0.as_raw_handle(), &job);
    assert!(!job.is_empty().unwrap());
    assert!(!directory.path().join("leaf.ready").exists());

    resume_prepared(&child.0).unwrap();
    wait_until(|| directory.path().join("leaf.ready").exists());
    job.terminate().unwrap();
    assert!(!child.wait().success());
    wait_until(|| job.is_empty().unwrap());
}

#[test]
fn resume_rejects_an_extra_suspension_without_running_user_code() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = helper_command("leaf", directory.path());
    prepare(&mut command);
    let mut child = ChildGuard(command.spawn().unwrap());
    let job = Job::attach(&child.0).unwrap();
    let thread_id = super::prepared_thread_id(child.0.id()).unwrap();
    let primary_thread = super::OwnedHandle::open_thread(thread_id).unwrap();
    // SAFETY: `primary_thread` is an OwnedHandle opened with THREAD_SUSPEND_RESUME access and stays
    // open until the end of this test.
    assert_eq!(unsafe { SuspendThread(primary_thread.raw()) }, 1);

    let error = resume_prepared(&child.0).unwrap_err();

    assert!(error.to_string().contains("suspend count 2"), "{error}");
    assert!(!directory.path().join("leaf.ready").exists());
    job.terminate().unwrap();
    assert!(!child.wait().success());
}

#[test]
fn containment_terminates_root_and_descendant() {
    let (_directory, mut root, containment, leaf) = process_tree();

    containment.terminate().unwrap();

    assert!(!root.wait().success());
    leaf.wait();
    wait_until(|| containment.is_empty().unwrap());
}

#[test]
fn a_stop_request_sends_nothing_and_leaves_the_tree_running() {
    let (_directory, mut root, containment, leaf) = process_tree();

    containment.request_stop().unwrap();
    thread::sleep(Duration::from_millis(100));

    assert!(!child_has_exited(&mut root.0).unwrap());
    containment.terminate().unwrap();
    assert!(!root.wait().success());
    leaf.wait();
    wait_until(|| containment.is_empty().unwrap());
    containment.request_stop().unwrap();
}

#[test]
fn closing_the_job_kills_root_and_descendant() {
    let (_directory, mut root, containment, leaf) = process_tree();

    drop(containment);

    assert_eq!(root.wait().code(), Some(1));
    leaf.wait();
}

#[test]
fn aborting_an_attached_child_cleans_up_the_tree() {
    let (_directory, mut root, containment, leaf) = process_tree();

    let cleanup = crate::abort_attached_child(&mut root.0, &containment);

    assert!(cleanup.complete, "{}", cleanup.detail);
    leaf.wait();
    assert!(containment.is_empty().unwrap());
}

#[test]
fn aborting_a_prepared_child_never_runs_user_code() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = helper_command("leaf", directory.path());
    prepare(&mut command);
    let mut child = ChildGuard(command.spawn().unwrap());

    let cleanup = crate::abort_prepared_child(&mut child.0);

    assert!(cleanup.complete, "{}", cleanup.detail);
    assert!(!child.wait().success());
    assert!(!directory.path().join("leaf.ready").exists());
}

#[test]
fn repeated_exit_probes_preserve_the_child_exit_status() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = helper_command("immediate", directory.path());
    let (child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    let mut child = ChildGuard(child);

    wait_until(|| child_has_exited(&mut child.0).unwrap());
    assert!(child_has_exited(&mut child.0).unwrap());
    assert!(child.wait().success());
    wait_until(|| containment.is_empty().unwrap());
}

#[test]
fn snapshot_entries_must_include_the_owner_field() {
    assert_eq!(
        validate_thread_entry_size(0).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert!(validate_thread_entry_size(15).is_err());
    validate_thread_entry_size(16).unwrap();
}

#[test]
fn spawn_errors_are_classified_before_containment() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = Command::new(directory.path().join("missing.exe"));

    let error = ProcessContainment::spawn(&mut command).unwrap_err();

    assert_eq!(error.stage(), ProcessSpawnStage::Spawn);
    assert!(error.cleanup_complete());
}

fn process_tree() -> (tempfile::TempDir, ChildGuard, ProcessContainment, ProcessGuard) {
    fn require_send_sync<T: Send + Sync>(_: &T) {}

    assert_eq!(
        ProcessContainment::host_guarantee(),
        Some(ProcessContainmentGuarantee::CompleteDescendantTree)
    );
    let directory = tempfile::tempdir().unwrap();
    let mut command = helper_command("root", directory.path());
    let (child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    let root = ChildGuard(child);
    require_send_sync(&containment);
    let ready = directory.path().join("root.ready");
    wait_until(|| ready.exists());
    let leaf_id = fs::read_to_string(ready).unwrap().parse().unwrap();
    let leaf = ProcessGuard::open(leaf_id);
    assert_in_job(root.0.as_raw_handle(), &containment.job);
    assert_in_job(leaf.0.as_raw_handle(), &containment.job);
    assert!(!containment.is_empty().unwrap());
    let remaining = containment.describe_remaining();
    assert!(
        remaining.contains(&format!("pid={leaf_id}")) && remaining.contains(HELPER_TEST),
        "{remaining}"
    );
    (directory, root, containment, leaf)
}

fn helper_command(role: &str, directory: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE, role)
        .env(HELPER_DIRECTORY, directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn assert_in_job(process: HANDLE, job: &Job) {
    let mut contained = 0;
    // SAFETY: `process` is a live Child or ProcessGuard handle borrowed by every caller,
    // `job.handle` is the open job handle owned by the borrowed `job`, and `contained` is a live,
    // writable BOOL on this stack frame.
    let result = unsafe { IsProcessInJob(process, job.handle as HANDLE, &mut contained) };
    assert_ne!(result, 0, "{}", std::io::Error::last_os_error());
    assert_ne!(contained, 0, "process escaped its supervisor job");
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "Windows helper timed out");
        thread::sleep(POLL);
    }
}

fn wait_for_exit(handle: HANDLE) {
    // SAFETY: Every caller passes the raw handle of a Child or ProcessGuard it borrows, so the
    // handle is open and has SYNCHRONIZE access for this wait.
    let result = unsafe { WaitForSingleObject(handle, TIMEOUT.as_millis() as u32) };
    assert_eq!(result, WAIT_OBJECT_0, "process did not exit: wait={result}");
}

struct ChildGuard(Child);

impl ChildGuard {
    fn wait(&mut self) -> ExitStatus {
        wait_for_exit(self.0.as_raw_handle());
        self.0.wait().unwrap()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        // SAFETY: `self.0` is the Child this guard owns; its process handle stays open until the
        // Child itself drops after this function.
        if unsafe { WaitForSingleObject(self.0.as_raw_handle(), TIMEOUT.as_millis() as u32) } == WAIT_OBJECT_0 {
            let _ = self.0.wait();
        }
    }
}

struct ProcessGuard(OwnedHandle);

impl ProcessGuard {
    fn open(process_id: u32) -> Self {
        // SAFETY: OpenProcess takes no pointers, only an access mask, an inherit flag, and a
        // process id; failure returns null, which is asserted below.
        let handle = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                process_id,
            )
        };
        assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
        // SAFETY: `handle` was just returned non-null by OpenProcess, and nothing else owns it, so
        // OwnedHandle takes sole ownership and closes it once.
        Self(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn wait(&self) {
        wait_for_exit(self.0.as_raw_handle());
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the OwnedHandle this guard owns, opened with PROCESS_SYNCHRONIZE and
        // PROCESS_TERMINATE access, so it stays open for all three calls.
        unsafe {
            if WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_TIMEOUT {
                TerminateProcess(self.0.as_raw_handle(), 1);
                WaitForSingleObject(self.0.as_raw_handle(), TIMEOUT.as_millis() as u32);
            }
        }
    }
}
