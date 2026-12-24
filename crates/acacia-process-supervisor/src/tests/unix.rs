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

/// The bystanders start as any code may start a child, and one forked while
/// the script is written holds a copy of every file this process has open.
#[test]
fn a_written_executable_is_never_busy() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let directory = tempfile::tempdir().expect("create a scratch directory");
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let bystanders = [(); 4].map(|()| {
            scope.spawn(|| {
                while !stop.load(Ordering::Acquire) {
                    let status = Command::new("/usr/bin/true").status().expect("run a bystander");
                    assert!(status.success());
                }
            })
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
        for bystander in bystanders {
            bystander.join().expect("join a bystander thread");
        }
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

#[test]
fn write_executable_writes_contents_larger_than_a_pipe_holds() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    let contents: Vec<u8> = (0..1_000_003_u32).map(|index| (index % 251) as u8).collect();
    crate::write_executable(&path, contents.as_slice()).expect("write the executable");
    assert!(std::fs::read(&path).unwrap() == contents);
}

/// Reads one block, then fails; before each read it checks that the file being
/// replaced is still the previous one.
struct BrokenArchive<'a> {
    replaced: &'a Path,
    blocks: usize,
}

impl Read for BrokenArchive<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        assert_eq!(fs::read(self.replaced)?, b"previous");
        self.blocks += 1;
        if self.blocks > 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "broken archive"));
        }
        buffer.fill(b'x');
        Ok(buffer.len())
    }
}

/// The names in `directory`, which a failed write must leave as they were.
fn names(directory: &Path) -> Vec<std::ffi::OsString> {
    fs::read_dir(directory)
        .expect("list the scratch directory")
        .map(|entry| entry.expect("read an entry").file_name())
        .collect()
}

#[test]
fn a_write_that_fails_part_way_leaves_the_previous_executable() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    crate::write_executable(&path, &b"previous"[..]).expect("write the previous executable");
    let broken = BrokenArchive {
        replaced: &path,
        blocks: 0,
    };
    let error = crate::write_executable(&path, broken).expect_err("the contents cannot be read");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(error.to_string(), format!("write {}: broken archive", path.display()));
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    assert_eq!(names(directory.path()), ["tool"]);
}

#[test]
fn a_rename_that_fails_leaves_nothing_beside_the_target() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    fs::create_dir(&path).expect("create a folder where the file should go");
    let error = crate::write_executable(&path, &b"body"[..]).expect_err("a folder is in the way");
    assert_eq!(error.kind(), io::ErrorKind::IsADirectory);
    assert!(path.is_dir());
    assert_eq!(names(directory.path()), ["tool"]);
}

/// Each writer's script exits with a status of its own and is longer than a
/// pipe holds. Two writers sharing one file beside the target would mix their
/// scripts or fail to rename it, and a target renamed before it is executable
/// would refuse to start.
#[test]
fn a_target_replaced_by_several_writers_at_once_always_runs() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    let script = |status: i32| format!("#!/bin/sh\nexit {status}\n{}", "#\n".repeat(50_000));
    crate::write_executable(&path, script(1).as_bytes()).expect("write the first script");
    std::thread::scope(|scope| {
        let writers = [1, 2, 3, 4].map(|status| {
            let (path, script) = (&path, script(status));
            scope.spawn(move || {
                for _ in 0..50 {
                    crate::write_executable(path, script.as_bytes()).expect("replace the script");
                }
            })
        });
        while writers.iter().any(|writer| !writer.is_finished()) {
            let status = Command::new(&path).status().expect("start the target");
            assert!(matches!(status.code(), Some(1..=4)), "{status}");
        }
    });
    let last = fs::read_to_string(&path).expect("read the last script");
    assert!((1..=4).any(|status| last == script(status)));
    assert_eq!(names(directory.path()), ["tool"]);
}

#[test]
fn a_writer_that_fails_gives_the_caller_its_error() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("missing/tool");
    let error = crate::write_executable(&path, &b"body"[..]).expect_err("the folder does not exist");
    let message = error.to_string();
    assert!(
        message.starts_with(&format!("write {}: tee: ", path.display())),
        "{message}"
    );
    assert!(names(directory.path()).is_empty());
}

#[test]
fn a_missing_writer_gives_the_caller_its_error() {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "unix::tests::missing_writer_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PATH", "/nonexistent");
    let output = command.output().expect("run the child without a tee");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs in a process of its own, since `PATH` belongs to the whole process.
#[test]
#[ignore = "private subprocess entry; invoked by a_missing_writer_gives_the_caller_its_error"]
fn missing_writer_child() {
    let directory = tempfile::tempdir().expect("create a scratch directory");
    let path = directory.path().join("tool");
    let error = crate::write_executable(&path, &b"body"[..]).expect_err("there is no tee");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(
        error
            .to_string()
            .starts_with(&format!("write {}: start tee: ", path.display())),
        "{error}"
    );
    assert!(names(directory.path()).is_empty());
}
