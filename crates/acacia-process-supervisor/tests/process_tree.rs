#![cfg(unix)]

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{child_has_exited, wait_error_means_reaped, ProcessContainment};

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
    assert_eq!(role, "root");
    let pid_file = PathBuf::from(
        std::env::var_os(HELPER_PID_FILE_ENV).expect("root helper requires a PID file"),
    );
    let mut leaf = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, "leaf")
        .spawn()
        .unwrap();
    fs::write(pid_file, format!("{} {}", std::process::id(), leaf.id())).unwrap();
    let _ = leaf.wait();
}

#[test]
fn containment_terminates_the_root_and_its_descendant() {
    let temporary = tempfile::tempdir().unwrap();
    let pid_file = temporary.path().join("process-tree.pids");
    let mut command = helper_command("root", Some(&pid_file));
    ProcessContainment::prepare(&mut command);
    let child = SpawnGuard::new(command.spawn().unwrap(), true);
    let containment = ProcessContainment::attach(child.child()).unwrap();
    let child = child.into_child();
    let mut tree = ChildTree::new(child, containment);
    let process_ids = wait_for_process_ids(&pid_file);

    if let Err(error) = tree.terminate() {
        tree.kill_individually(&process_ids);
        panic!("process-group termination failed: {error}");
    }

    for process_id in process_ids {
        wait_until_process_is_gone(process_id);
    }
}

#[test]
fn containment_rejects_a_child_spawned_without_preparation() {
    let child = SpawnGuard::new(helper_command("leaf", None).spawn().unwrap(), false);

    let error = ProcessContainment::attach(child.child()).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    let mut child = child.into_child();
    child.kill().unwrap();
    child.wait().unwrap();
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
        libc::ECHILD
    )));
    assert!(!wait_error_means_reaped(&io::Error::from_raw_os_error(
        libc::EINVAL
    )));
}

fn helper_command(role: &str, pid_file: Option<&Path>) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, role)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(pid_file) = pid_file {
        command.env(HELPER_PID_FILE_ENV, pid_file);
    }
    command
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
        assert!(
            Instant::now() < deadline,
            "helper did not publish the process tree"
        );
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

fn process_exists(process_id: u32) -> bool {
    let result = unsafe { libc::kill(process_id as i32, 0) };
    result == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

struct ChildTree {
    child: Child,
    containment: ProcessContainment,
    terminated: bool,
}

struct SpawnGuard {
    child: Option<Child>,
    process_group: bool,
}

impl SpawnGuard {
    fn new(child: Child, process_group: bool) -> Self {
        Self {
            child: Some(child),
            process_group,
        }
    }

    fn child(&self) -> &Child {
        self.child.as_ref().unwrap()
    }

    fn into_child(mut self) -> Child {
        self.child.take().unwrap()
    }
}

impl Drop for SpawnGuard {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if self.process_group {
            if let Ok(process_id) = i32::try_from(child.id()) {
                unsafe {
                    libc::kill(-process_id, libc::SIGKILL);
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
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
            if let Ok(process_id) = i32::try_from(*process_id) {
                unsafe {
                    libc::kill(process_id, libc::SIGKILL);
                }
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
