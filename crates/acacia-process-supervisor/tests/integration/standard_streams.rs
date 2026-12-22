use std::{
    io::Write,
    process::{Command, Stdio},
};

use acacia_process_supervisor::take_stdout;

const TAKES_STDOUT_ENV: &str = "ACACIA_PROCESS_SUPERVISOR_TAKES_STDOUT";

#[test]
fn a_taken_stdout_carries_only_what_its_holder_writes() {
    if std::env::var_os(TAKES_STDOUT_ENV).is_some() {
        println!("before");
        let mut answer = take_stdout().unwrap();
        println!("own print");
        assert!(Command::new("/bin/echo").arg("child print").status().unwrap().success());
        writeln!(answer, "answer").unwrap();
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "standard_streams::a_taken_stdout_carries_only_what_its_holder_writes",
            "--nocapture",
        ])
        .env(TAKES_STDOUT_ENV, "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stdout.contains("before\nanswer\n"), "{stdout}");
    for print in ["own print\n", "child print\n"] {
        assert!(!stdout.contains(print), "{stdout}");
        assert!(stderr.contains(print), "{stderr}");
    }
}
