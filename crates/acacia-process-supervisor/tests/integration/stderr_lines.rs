use std::{
    process::{Command, Stdio},
    time::Duration,
};

use acacia_process_supervisor::LineChannel;

use crate::{EscapedProcessGuard, helper_command, process_exists, wait_for_process_id};

const READS_STDERR_ENV: &str = "ACACIA_PROCESS_SUPERVISOR_READS_STDERR";

#[test]
fn lines_read_from_a_child_still_reach_this_processs_own_stderr() {
    if std::env::var_os(READS_STDERR_ENV).is_some() {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "echo 'the child warns' >&2; IFS= read -r request; echo answer; IFS= read -r end",
        ]);
        let mut channel = LineChannel::spawn_reading_stderr(&mut command, Duration::from_secs(5)).unwrap();
        assert_eq!(channel.exchange("request\n".to_owned()).unwrap().0, "answer\n");
        channel.close(None).unwrap();
        assert_eq!(channel.take_stderr_lines().lines, ["the child warns"]);
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stderr_lines::lines_read_from_a_child_still_reach_this_processs_own_stderr",
            "--nocapture",
        ])
        .env(READS_STDERR_ENV, "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.matches("the child warns\n").count(), 1, "{stderr}");
}

#[test]
fn the_reader_ends_with_the_child_while_a_descendant_keeps_its_stderr_open() {
    let temporary = tempfile::tempdir().unwrap();
    let pid_file = temporary.path().join("escaped-session.pid");
    let mut command = helper_command("escaped-session-sharing-stderr", Some(&pid_file));
    let mut channel = LineChannel::spawn_reading_stderr(&mut command, Duration::from_secs(5)).unwrap();
    let process_id = wait_for_process_id(&pid_file);
    let mut escaped = EscapedProcessGuard::new(process_id);

    channel.close(None).unwrap();

    let read = channel.take_stderr_lines().lines;
    assert!(read.iter().any(|line| line == "last words"), "{read:?}");
    assert!(
        process_exists(process_id),
        "the descendant {process_id} ended with the child, so it held nothing open"
    );
    escaped.cleanup().unwrap();
}
