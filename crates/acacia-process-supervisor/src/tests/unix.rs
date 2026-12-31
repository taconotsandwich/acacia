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
fn a_group_whose_leader_was_reaped_and_only_holds_an_unreaped_member_is_empty() {
    let mut leader_cmd = Command::new("/bin/sh");
    leader_cmd
        .args(["-c", "read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    prepare(&mut leader_cmd);
    let mut leader = leader_cmd.spawn().expect("spawn group leader");
    let group = ProcessGroup::attach(&leader).expect("attach group leader");

    let mut member_cmd = Command::new("/usr/bin/true");
    member_cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(group.id.as_raw_nonzero().get());
    let mut member = member_cmd.spawn().expect("spawn short-lived group member");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !child_has_exited(&mut member).expect("probe member exit") {
        assert!(Instant::now() < deadline, "member did not exit before deadline");
        std::thread::sleep(Duration::from_millis(1));
    }

    drop(leader.stdin.take());
    leader.wait().expect("reap the group leader");

    let empty = group.is_empty();
    member.wait().expect("reap the exited group member");

    assert!(
        empty.expect("probe group after leader reap with unreaped member zombie"),
        "a group whose leader was reaped and whose only remaining member is a zombie must be empty"
    );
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

#[test]
fn procfs_group_inspection_formats_command_lines_and_zombies_in_pid_order() {
    let fake_proc = tempfile::tempdir().expect("create fake proc root");
    let write_proc = |dir_name: &str, stat: Option<&str>, cmdline: Option<&[u8]>| {
        let dir = fake_proc.path().join(dir_name);
        fs::create_dir_all(&dir).unwrap();
        if let Some(stat) = stat {
            fs::write(dir.join("stat"), stat).unwrap();
        }
        if let Some(cmdline) = cmdline {
            fs::write(dir.join("cmdline"), cmdline).unwrap();
        }
    };

    write_proc(
        "self",
        Some("1 (init) S 0 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1"),
        Some(b"/sbin/init\0"),
    );
    write_proc("10", None, None);
    write_proc("11", Some("malformed without parens"), None);
    write_proc(
        "12",
        Some("12 )reversed( S 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1"),
        None,
    );
    write_proc("13", Some("13 (short) S 1 42 42"), None);
    write_proc(
        "25",
        Some("25 (other) S 1 99 99 0 -1 0 0 0 0 0 0 0 0 0 20 0 1"),
        Some(b"/bin/other\0"),
    );
    write_proc(
        "200",
        Some("200 (weird (comm) z) Z 42 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1"),
        Some(b"\0"),
    );
    write_proc(
        "42",
        Some("42 (dotnet) S 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 4"),
        Some(b"/usr/bin/dotnet\0publish\0\0my project.csproj\0a\"b\0c\\d\0"),
    );

    assert_eq!(
        describe_procfs_group(fake_proc.path(), 42),
        concat!(
            r#"pid=42 ppid=1 state=S comm=dotnet cmd=/usr/bin/dotnet publish "" "my project.csproj" "a\"b" "c\\d", "#,
            "pid=200 ppid=42 state=Z comm=weird (comm) z cmd=<empty>",
        )
    );
    assert_eq!(describe_procfs_group(fake_proc.path(), 777), "none");
    let missing = describe_procfs_group(&fake_proc.path().join("missing"), 42);
    assert!(missing.starts_with("read "), "{missing}");
    assert_eq!(format_cmdline(b""), "<empty>");
}

#[test]
fn ps_group_parser_filters_matching_group_and_preserves_command_lines() {
    let sample = "\
  not-a-pid 1 42 S /bin/ignored
  103 100 42
  999 1 88 S /usr/bin/other
  220 100 42 Z   
  105 100 42 S   /usr/bin/python3 -E  \"/path with spaces/emcc.py\"
";
    assert_eq!(
        parse_ps_group(sample, 42),
        concat!(
            r#"pid=105 ppid=100 state=S cmd=/usr/bin/python3 -E  "/path with spaces/emcc.py", "#,
            "pid=220 ppid=100 state=Z cmd=<empty>",
        )
    );
    assert_eq!(parse_ps_group(sample, 555), "none");
    assert_eq!(parse_ps_group("", 42), "none");
}

#[test]
fn non_leader_zombie_filters_reject_live_members_and_unreaped_group_leaders() {
    use std::collections::BTreeSet;

    let fake_proc = tempfile::tempdir().expect("create fake proc root");
    let write_proc = |dir_name: &str, stat: &str| {
        let dir = fake_proc.path().join(dir_name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("stat"), stat).unwrap();
    };

    write_proc("200", "200 (msbuild) Z 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1");
    write_proc("201", "201 (reaping) X 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1");
    write_proc("202", "202 (reaping2) x 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 0");
    assert_eq!(
        procfs_non_leader_zombies(fake_proc.path(), 42),
        Some(BTreeSet::from([200, 201, 202]))
    );
    assert_eq!(procfs_non_leader_zombies(fake_proc.path(), 99), Some(BTreeSet::new()));
    assert!(procfs_non_leader_zombies(&fake_proc.path().join("missing"), 42).is_none());

    // An unreaped group leader (pid == pgrp) keeps containment non-empty even in Z.
    write_proc("42", "42 (leader) Z 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1");
    assert!(procfs_non_leader_zombies(fake_proc.path(), 42).is_none());
    fs::remove_dir_all(fake_proc.path().join("42")).unwrap();

    // A live non-leader member keeps containment non-empty.
    write_proc("203", "203 (worker) S 1 42 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 1");
    assert!(procfs_non_leader_zombies(fake_proc.path(), 42).is_none());
    fs::remove_dir_all(fake_proc.path().join("203")).unwrap();

    // A member whose main thread exited (`state=Z`) while a second thread still runs
    // (`num_threads=2`) is still executing code and must keep containment non-empty.
    write_proc("204", "204 (multithread) Z 1 42 42 0 -1 0 0 0 0 0 0 0 0 0 20 0 2");
    assert!(
        procfs_non_leader_zombies(fake_proc.path(), 42).is_none(),
        "a Z process with 2 threads still has a live worker thread"
    );

    assert!(!two_pass_procfs_group_is_empty(
        None,
        || unreachable!(),
        || unreachable!()
    ));
    assert!(two_pass_procfs_group_is_empty(
        Some(BTreeSet::new()),
        || unreachable!(),
        || true,
    ));
    assert!(!two_pass_procfs_group_is_empty(
        Some(BTreeSet::new()),
        || unreachable!(),
        || false,
    ));
    assert!(!two_pass_procfs_group_is_empty(
        Some(BTreeSet::from([200])),
        || None,
        || unreachable!(),
    ));
    assert!(two_pass_procfs_group_is_empty(
        Some(BTreeSet::from([200, 201])),
        || Some(BTreeSet::from([200])),
        || false,
    ));
    assert!(!two_pass_procfs_group_is_empty(
        Some(BTreeSet::from([200])),
        || Some(BTreeSet::from([200, 205])),
        || true,
    ));
    assert!(two_pass_procfs_group_is_empty(
        Some(BTreeSet::from([200])),
        || Some(BTreeSet::new()),
        || true,
    ));
    assert!(!two_pass_procfs_group_is_empty(
        Some(BTreeSet::from([200])),
        || Some(BTreeSet::new()),
        || false,
    ));

    assert_eq!(ps_group_non_leader_zombies("220 1 42 Z+ <defunct>\n", 42), Some(true));
    assert_eq!(ps_group_non_leader_zombies("220 1 42 Z+ <defunct>\n", 99), Some(false));
    assert_eq!(ps_group_non_leader_zombies("42 1 42 Z <defunct>\n", 42), None);
    assert_eq!(ps_group_non_leader_zombies("220 1 42 S /bin/sleep 5\n", 42), None);
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
#[ignore = "subprocess helper invoked by the multithreaded main-thread exit test"]
fn exited_main_thread_child() {
    unsafe extern "C" {
        fn fork() -> i32;
        fn _exit(status: i32) -> !;
        fn syscall(num: core::ffi::c_long, ...) -> core::ffi::c_long;
    }

    #[cfg(target_arch = "x86_64")]
    const SYS_EXIT: core::ffi::c_long = 60;
    #[cfg(target_arch = "aarch64")]
    const SYS_EXIT: core::ffi::c_long = 93;

    let pid_file =
        std::path::PathBuf::from(std::env::var_os("ACACIA_ZOMBIE_HELPER_PID_FILE").expect("helper pid file"));
    let hold_file =
        std::path::PathBuf::from(std::env::var_os("ACACIA_ZOMBIE_HELPER_HOLD_FILE").expect("helper hold file"));
    // SAFETY: Forking before spawning the worker thread creates a single-threaded child in the
    // same process group whose calling thread is the thread-group leader (`tid == pid`).
    let forked = unsafe { fork() };
    assert!(forked >= 0, "fork failed");
    if forked > 0 {
        // SAFETY: Exit the libtest wrapper immediately without running stdio destructors twice.
        unsafe {
            _exit(0);
        }
    }

    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
    std::thread::spawn(move || {
        ready_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while hold_file.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: Exit the whole thread group once the parent removes `hold_file`.
        unsafe {
            _exit(0);
        }
    });
    ready_rx.recv().unwrap();
    let tmp_path = pid_file.with_extension("tmp");
    fs::write(&tmp_path, std::process::id().to_string()).unwrap();
    fs::rename(&tmp_path, &pid_file).unwrap();
    // SAFETY: Raw `SYS_exit` terminates only the calling thread (`tid == pid`), leaving the
    // thread-group leader in `EXIT_ZOMBIE` (`state=Z`, `num_threads=2`) while the worker thread
    // continues running without NPTL post-fork unwind hazards.
    unsafe {
        syscall(SYS_EXIT, 0_i32);
    }
    unreachable!("SYS_exit does not return");
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn a_member_whose_main_thread_exited_while_another_thread_runs_keeps_the_group_non_empty() {
    let scratch = tempfile::tempdir().expect("create scratch dir");
    let pid_file = scratch.path().join("member.pid");
    let hold_file = scratch.path().join("member.hold");
    fs::write(&hold_file, b"hold").expect("write hold file");

    let mut leader_cmd = Command::new("/bin/sh");
    leader_cmd
        .args(["-c", "read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    prepare(&mut leader_cmd);
    let mut leader = leader_cmd.spawn().expect("spawn group leader");
    let group = ProcessGroup::attach(&leader).expect("attach group leader");

    let mut member_cmd = Command::new(std::env::current_exe().unwrap());
    member_cmd
        .args([
            "--exact",
            "unix::tests::exited_main_thread_child",
            "--ignored",
            "--nocapture",
        ])
        .env("ACACIA_ZOMBIE_HELPER_PID_FILE", &pid_file)
        .env("ACACIA_ZOMBIE_HELPER_HOLD_FILE", &hold_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(group.id.as_raw_nonzero().get());
    let mut member = member_cmd.spawn().expect("spawn multithreaded group member");
    member.wait().expect("reap intermediate wrapper");

    let deadline = Instant::now() + Duration::from_secs(5);
    while !pid_file.exists() {
        assert!(Instant::now() < deadline, "helper did not publish grandchild pid");
        std::thread::sleep(Duration::from_millis(1));
    }
    let grandchild_pid: u32 = fs::read_to_string(&pid_file)
        .expect("read grandchild pid")
        .trim()
        .parse()
        .expect("parse grandchild pid");

    let stat_path = std::path::PathBuf::from(format!("/proc/{grandchild_pid}/stat"));
    loop {
        let raw = fs::read_to_string(&stat_path).expect("read grandchild /proc stat");
        if parse_proc_stat(&raw).is_some_and(|stat| stat.state == "Z") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "grandchild main thread did not enter Z state: {raw}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }

    drop(leader.stdin.take());
    leader.wait().expect("reap group leader");

    let empty = group.is_empty();

    let _ = fs::remove_file(&hold_file);
    while stat_path.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }

    assert!(
        !empty.expect("probe group with zombie main thread and live worker thread"),
        "a member whose main thread exited while another thread runs must keep the group non-empty"
    );
}

#[test]
fn ps_program_parser_takes_the_file_names_of_live_group_members() {
    let sample = "\
   42 S+   /Applications/Some Tool.app/Contents/MacOS/some tool
   42 Z    (gone)
  555 Ss   /bin/sh
   42 R    helper
";
    assert_eq!(
        parse_ps_programs(sample, 42),
        Some(vec!["some tool".into(), "helper".into()])
    );
    assert_eq!(parse_ps_programs(sample, 7), Some(Vec::new()));
    assert_eq!(parse_ps_programs("   42 S+\n", 42), None);
}
