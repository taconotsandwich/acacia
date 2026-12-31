#![cfg(unix)]

mod standard_streams;
mod stderr_lines;
#[cfg(feature = "trace")]
mod trace;

use std::{
    fs, io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{
    ProcessContainment, ProcessContainmentGuarantee, ProcessSpawnStage, child_has_exited, wait_error_means_reaped,
};
use rustix::{
    io::Errno,
    process::{Pid, Signal, kill_process, setsid, test_kill_process},
};

const HELPER_ROLE_ENV: &str = "ACACIA_PROCESS_SUPERVISOR_HELPER_ROLE";
const HELPER_PID_FILE_ENV: &str = "ACACIA_PROCESS_SUPERVISOR_HELPER_PID_FILE";
const HELPER_TEST: &str = "process_tree_helper";

#[test]
#[ignore = "subprocess helper"]
fn process_tree_helper() {
    let role = std::env::var_os(HELPER_ROLE_ENV).expect("helper role must be provided");
    if role == "immediate" {
        return;
    }
    if role == "leaf" {
        loop {
            thread::sleep(Duration::from_millis(100));
        }
    }
    if role == "escaped-session-leaf" {
        let pid_file = PathBuf::from(std::env::var_os(HELPER_PID_FILE_ENV).expect("session leaf requires a PID file"));
        let owner_directory = pid_file.parent().expect("PID file must have a parent");
        let deadline = Instant::now() + Duration::from_secs(30);
        while owner_directory.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        return;
    }
    if role == "escaped-session-root" || role == "escaped-session-sharing-stderr" {
        let shares_stderr = role == "escaped-session-sharing-stderr";
        let pid_file = PathBuf::from(std::env::var_os(HELPER_PID_FILE_ENV).expect("session root requires a PID file"));
        let mut leaf = Command::new(std::env::current_exe().unwrap());
        leaf.args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
            .env_clear()
            .env(HELPER_ROLE_ENV, "escaped-session-leaf")
            .env(HELPER_PID_FILE_ENV, &pid_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if shares_stderr { Stdio::inherit() } else { Stdio::null() });
        // SAFETY: The closure runs in the forked child before `exec` and only calls rustix
        // `setsid`, a single async-signal-safe syscall; converting its `Errno` into `io::Error`
        // wraps the raw code without allocating, and the closure captures nothing from the parent.
        unsafe {
            leaf.pre_exec(|| setsid().map(|_| ()).map_err(Into::into));
        }
        #[allow(clippy::zombie_processes)]
        let leaf = leaf.spawn().unwrap();
        if shares_stderr {
            eprintln!("last words");
        }
        fs::write(pid_file, leaf.id().to_string()).unwrap();
        return;
    }
    if role == "bound-parent" {
        let pid_file = PathBuf::from(std::env::var_os(HELPER_PID_FILE_ENV).expect("parent requires a PID file"));
        let (leaf, _containment) =
            ProcessContainment::spawn_bound_to_parent(&mut helper_command("leaf", None)).unwrap();
        fs::write(pid_file, format!("{} {}", std::process::id(), leaf.id())).unwrap();
        loop {
            thread::sleep(Duration::from_millis(100));
        }
    }
    assert_eq!(role, "root");
    let pid_file = PathBuf::from(std::env::var_os(HELPER_PID_FILE_ENV).expect("root helper requires a PID file"));
    let mut leaf = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, "leaf")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fs::write(pid_file, format!("{} {}", std::process::id(), leaf.id())).unwrap();
    let _ = leaf.wait();
}

#[test]
fn process_group_can_report_empty_while_a_setsid_descendant_lives() {
    assert_eq!(
        ProcessContainment::host_guarantee(),
        Some(ProcessContainmentGuarantee::ProcessGroupOnly)
    );
    let temporary = tempfile::tempdir().unwrap();
    let pid_file = temporary.path().join("escaped-session.pid");
    let mut command = helper_command("escaped-session-root", Some(&pid_file));
    let (mut child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    let process_id = wait_for_process_id(&pid_file);
    let mut escaped = EscapedProcessGuard::new(process_id);

    let status = child.wait().unwrap();

    assert!(status.success());
    wait_until_containment_is_empty(&containment);
    assert!(
        process_exists(process_id),
        "escaped setsid descendant {process_id} exited before the negative control observed it"
    );
    escaped.cleanup().unwrap();
}

#[test]
fn containment_terminates_the_root_and_its_descendant() {
    let temporary = tempfile::tempdir().unwrap();
    let pid_file = temporary.path().join("process-tree.pids");
    let mut command = helper_command("root", Some(&pid_file));
    let (child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    assert!(!containment.is_empty().unwrap());
    let mut tree = ChildTree::new(child, containment);
    let process_ids = wait_for_process_ids(&pid_file);

    if let Err(error) = tree.terminate() {
        tree.kill_individually(&process_ids);
        panic!("process-group termination failed: {error}");
    }

    for process_id in process_ids {
        wait_until_process_is_gone(process_id);
    }
    wait_until_containment_is_empty(&tree.containment);
}

#[test]
fn a_tree_bound_to_its_parent_ends_when_the_parent_is_killed() {
    let temporary = tempfile::tempdir().unwrap();
    let pid_file = temporary.path().join("bound.pids");
    let mut parent = helper_command("bound-parent", Some(&pid_file)).spawn().unwrap();
    let process_ids = wait_for_process_ids(&pid_file);
    let mut leaf = EscapedProcessGuard::new(process_ids[1]);
    assert_eq!(process_ids[0], parent.id());
    assert!(process_exists(process_ids[1]));

    parent.kill().unwrap();
    parent.wait().unwrap();

    wait_until_process_is_gone(process_ids[1]);
    leaf.cleanup().unwrap();
}

#[test]
fn a_tree_whose_containment_is_dropped_runs_on_and_is_not_bound_any_more() {
    let mut command = helper_command("leaf", None);
    let (mut child, containment) = ProcessContainment::spawn_bound_to_parent(&mut command).unwrap();

    drop(containment);

    let still_runs = !child_has_exited(&mut child).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(still_runs, "ending the watch ended the tree");
}

#[test]
fn a_tree_that_heeds_a_stop_request_ends_by_itself_with_its_own_status() {
    let directory = tempfile::tempdir().unwrap();
    let mut tree = contained_script(directory.path(), "trap 'exit 7' TERM; sleep 30 & touch ready; wait");
    wait_until_exists(&directory.path().join("ready"));

    tree.containment.request_stop().unwrap();

    assert_eq!(tree.child.wait().unwrap().code(), Some(7));
    wait_until_containment_is_empty(&tree.containment);
}

#[test]
fn a_process_that_ignores_a_stop_request_runs_until_it_is_terminated() {
    let directory = tempfile::tempdir().unwrap();
    let mut tree = contained_script(
        directory.path(),
        "trap 'touch asked' TERM; touch ready; while :; do sleep 0.05; done",
    );
    wait_until_exists(&directory.path().join("ready"));

    tree.containment.request_stop().unwrap();
    wait_until_exists(&directory.path().join("asked"));

    assert!(!child_has_exited(&mut tree.child).unwrap());
    tree.terminate().unwrap();
    wait_until_containment_is_empty(&tree.containment);
}

#[test]
fn a_stop_request_to_a_tree_that_has_ended_succeeds() {
    let mut command = helper_command("immediate", None);
    let (mut child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    child.wait().unwrap();
    wait_until_containment_is_empty(&containment);

    containment.request_stop().unwrap();
}

#[test]
fn containment_empty_requires_root_reap() {
    let mut command = helper_command("leaf", None);
    let (mut child, containment) = ProcessContainment::spawn(&mut command).unwrap();

    containment.terminate().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !child_has_exited(&mut child).unwrap() {
        assert!(Instant::now() < deadline, "terminated root did not exit");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !containment.is_empty().unwrap(),
        "an unreaped group leader must keep containment non-empty"
    );

    child.wait().unwrap();
    wait_until_containment_is_empty(&containment);
}

#[test]
fn spawn_errors_are_classified_before_containment() {
    let mut command = Command::new("/acacia/process-supervisor/missing-executable");

    let error = ProcessContainment::spawn(&mut command).unwrap_err();

    assert_eq!(error.stage(), ProcessSpawnStage::Spawn);
    assert!(error.cleanup_complete());
}

#[test]
fn child_exit_probe_does_not_reap_the_child() {
    let mut child = helper_command("immediate", None).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !child_has_exited(&mut child).unwrap() {
        assert!(Instant::now() < deadline, "helper did not exit");
        thread::sleep(Duration::from_millis(10));
    }

    let status = child.wait().unwrap();

    assert!(status.success());
}

#[test]
fn reaped_wait_errors_are_classified_without_consuming_other_errors() {
    assert!(wait_error_means_reaped(&io::Error::from_raw_os_error(
        Errno::CHILD.raw_os_error()
    )));
    assert!(!wait_error_means_reaped(&io::Error::from_raw_os_error(
        Errno::INVAL.raw_os_error()
    )));
}

fn helper_command(role: &str, pid_file: Option<&Path>) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, role)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(pid_file) = pid_file {
        command.env(HELPER_PID_FILE_ENV, pid_file);
    }
    command
}

fn contained_script(directory: &Path, script: &str) -> ChildTree {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", script])
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    ChildTree::new(child, containment)
}

fn wait_until_exists(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "the script did not write {}", path.display());
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_process_id(path: &Path) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(contents) = fs::read_to_string(path)
            && let Ok(process_id) = contents.parse::<u32>()
        {
            return process_id;
        }
        assert!(
            Instant::now() < deadline,
            "helper did not publish the escaped process identifier"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_process_ids(path: &Path) -> Vec<u32> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(contents) = fs::read_to_string(path) {
            let process_ids = contents
                .split_whitespace()
                .map(|field| field.parse::<u32>().unwrap())
                .collect::<Vec<_>>();
            if process_ids.len() == 2 {
                return process_ids;
            }
        }
        assert!(Instant::now() < deadline, "helper did not publish the process tree");
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until_process_is_gone(process_id: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_exists(process_id) {
        assert!(
            Instant::now() < deadline,
            "process {process_id} survived containment termination"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until_containment_is_empty(containment: &ProcessContainment) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !containment.is_empty().unwrap() {
        assert!(Instant::now() < deadline, "terminated containment retained a process");
        thread::sleep(Duration::from_millis(10));
    }
}

fn process_exists(process_id: u32) -> bool {
    let process_id =
        Pid::from_raw(i32::try_from(process_id).expect("helper PID fits the platform")).expect("nonzero helper PID");
    test_kill_process(process_id) != Err(Errno::SRCH)
}

struct EscapedProcessGuard {
    process_id: u32,
    cleaned: bool,
}

impl EscapedProcessGuard {
    const fn new(process_id: u32) -> Self {
        Self {
            process_id,
            cleaned: false,
        }
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if self.cleaned {
            return Ok(());
        }
        let process_id = i32::try_from(self.process_id).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "escaped process identifier does not fit the platform PID type",
            )
        })?;
        let process_id = Pid::from_raw(process_id).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "escaped process identifier must be nonzero",
            )
        })?;
        match kill_process(process_id, Signal::KILL) {
            Ok(()) | Err(Errno::SRCH) => {}
            Err(error) => return Err(error.into()),
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while process_exists(self.process_id) {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "escaped process {} did not terminate before the cleanup deadline",
                        self.process_id
                    ),
                ));
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.cleaned = true;
        Ok(())
    }
}

impl Drop for EscapedProcessGuard {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

struct ChildTree {
    child: Child,
    containment: ProcessContainment,
    terminated: bool,
}

impl ChildTree {
    fn new(child: Child, containment: ProcessContainment) -> Self {
        Self {
            child,
            containment,
            terminated: false,
        }
    }

    fn terminate(&mut self) -> io::Result<()> {
        self.containment.terminate()?;
        self.child.wait()?;
        self.terminated = true;
        Ok(())
    }

    fn kill_individually(&mut self, process_ids: &[u32]) {
        for process_id in process_ids.iter().rev() {
            if let Some(process_id) = i32::try_from(*process_id).ok().and_then(Pid::from_raw) {
                let _ = kill_process(process_id, Signal::KILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.terminated = true;
    }
}

impl Drop for ChildTree {
    fn drop(&mut self) {
        if !self.terminated {
            let _ = self.containment.terminate();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
