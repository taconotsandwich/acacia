use std::{
    fs::File,
    io::{Read, Write},
    process::{Command, Stdio},
};

use acacia_process_supervisor::{take_stdin, take_stdout};

const TAKES_STDIN_ENV: &str = "ACACIA_PROCESS_SUPERVISOR_TAKES_STDIN";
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

#[test]
fn a_taken_stdin_is_read_by_its_holder_alone() {
    if std::env::var_os(TAKES_STDIN_ENV).is_some() {
        let mut question = take_stdin().unwrap();
        assert_eq!(std::io::read_to_string(std::io::stdin()).unwrap(), "");
        let child = Command::new("/bin/cat").stdin(Stdio::inherit()).output().unwrap();
        assert!(child.status.success() && child.stdout.is_empty(), "{child:?}");
        let mut asked = String::new();
        question.read_to_string(&mut asked).unwrap();
        assert_eq!(asked, "question");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let question = directory.path().join("question");
    std::fs::write(&question, "question").unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "standard_streams::a_taken_stdin_is_read_by_its_holder_alone"])
        .env(TAKES_STDIN_ENV, "1")
        .stdin(File::open(&question).unwrap())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}
