use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use super::*;

fn spawn_exited_child() -> Child {
    let mut command = Command::new("/usr/bin/true");
    command.stdout(Stdio::null()).stderr(Stdio::null());
    prepare(&mut command);
    let mut child = command.spawn().expect("spawn a child that exits at once");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !child_has_exited(&mut child).expect("probe the child for its exit") {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("child did not exit before the probe deadline");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    child
}

#[test]
fn probing_a_running_child_returns_without_waiting_for_its_exit() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn a child waiting for stdin");

    let exited = child_has_exited(&mut child);

    drop(child.stdin.take());
    child.wait().expect("reap the child after closing stdin");
    assert!(!exited.expect("probe a running child"));
}

#[test]
fn repeated_exit_probes_leave_the_child_available_to_reap() {
    let mut child = spawn_exited_child();

    let exited_again = child_has_exited(&mut child);
    let status = child.wait().expect("reap the child after repeated exit probes");

    assert!(exited_again.expect("probe an exited child again"));
    assert!(status.success());
}

#[test]
fn probing_a_reaped_child_preserves_the_kernel_wait_error() {
    let mut child = spawn_exited_child();
    child.wait().expect("reap the child");

    let error = child_has_exited(&mut child).expect_err("a reaped child cannot be probed");

    assert_eq!(error.raw_os_error(), Some(Errno::CHILD.raw_os_error()));
    assert!(wait_error_means_reaped(&error));
    assert!(!wait_error_means_reaped(&std::io::Error::other("probe failed")));
}

// macOS answers getpgid for live processes only, so a child that finishes before
// the parent looks its group up is refused with ESRCH even though the child has
// not been reaped. Preparing the command already fixed the group, so attaching
// has to succeed on that answer instead of failing the whole spawn.
#[test]
fn a_child_that_exits_before_the_lookup_still_attaches_to_its_own_group() {
    let mut child = spawn_exited_child();

    let group = ProcessGroup::attach(&child).expect("attach a child that has already exited");

    assert_eq!(group.id, Pid::from_child(&child));
    child.wait().expect("reap the child");
}

// An unreaped exit leaves a group the kernel refuses to signal, which is not a
// containment failure: there is nothing left in it to terminate.
#[test]
fn terminating_a_group_holding_only_an_unreaped_exit_succeeds() {
    let mut child = spawn_exited_child();
    let group = ProcessGroup::attach(&child).expect("attach a child that has already exited");

    group.terminate().expect("terminate a group with nothing to signal");
    abort_prepared(&child).expect("abort a prepared child with nothing to signal");

    child.wait().expect("reap the child");
}

#[test]
fn prepared_group_probes_reject_zero_and_out_of_range_identifiers() {
    for child_id in [0, i32::MAX as u32 + 1, u32::MAX] {
        let error = prepared_is_empty(child_id).expect_err("reject an invalid process group");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}

#[test]
fn an_unprepared_child_cannot_attach_to_its_parents_group() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn a child in the parent process group");

    let attachment = ProcessGroup::attach(&child);

    drop(child.stdin.take());
    child.wait().expect("reap the unprepared child");
    let error = attachment.expect_err("reject a child that is not its group leader");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("prepare the command before spawning"));
}

#[test]
fn a_written_executable_is_never_busy() {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "unix::tests::written_executable_child",
        "--ignored",
        "--nocapture",
    ]);
    let output = crate::run_captured(
        &mut command,
        "written executable child",
        Some(Instant::now() + Duration::from_secs(60)),
        &|| false,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs in a process of its own: a sibling test that forks outside the gate
/// would otherwise hold the written file open and make the run fail.
#[test]
#[ignore = "private subprocess entry; invoked by a_written_executable_is_never_busy"]
fn written_executable_child() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let directory = tempfile::tempdir().expect("create a scratch directory");
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let spawner = scope.spawn(|| {
            while !stop.load(Ordering::Acquire) {
                let mut command = Command::new("/usr/bin/true");
                let (mut child, _containment) =
                    crate::ProcessContainment::spawn(&mut command).expect("start a bystander");
                child.wait().expect("reap the bystander");
            }
        });
        let outcome: Result<(), String> = (0..300).try_for_each(|round| {
            let path = directory.path().join(format!("script-{round}"));
            crate::write_executable(&path, &b"#!/bin/sh\n"[..]).expect("write the script");
            let status = Command::new(&path)
                .status()
                .map_err(|error| format!("run {}: {error}", path.display()))?;
            assert!(status.success());
            Ok(())
        });
        stop.store(true, Ordering::Release);
        spawner.join().expect("join the bystander thread");
        outcome.expect("every written script runs");
    });
}

#[test]
fn write_executable_replaces_the_contents_and_marks_the_file_executable() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    std::fs::write(&path, b"a much longer previous body").expect("seed the file");
    crate::write_executable(&path, &b"short"[..]).expect("write the executable");
    assert_eq!(std::fs::read(&path).unwrap(), b"short");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
}
