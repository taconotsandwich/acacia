use super::*;

#[test]
fn process_queries_distinguish_live_and_reaped_children() {
    assert!(process_is_running(std::process::id()).unwrap());
    assert!(!process_is_running(0).unwrap());
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "liveness_tests::process_probe_helper",
            "--ignored",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let (mut child, containment) = ProcessContainment::spawn(&mut command).unwrap();
    let pid = child.id();
    let live = process_is_running(pid);
    containment.terminate().unwrap();
    child.wait().unwrap();
    assert!(live.unwrap());
    assert!(!process_is_running(pid).unwrap());
}

#[test]
#[ignore = "bounded child used by the process liveness regression"]
fn process_probe_helper() {
    if std::env::var_os("ACACIA_PROBE_STILL_ACTIVE_EXIT").is_some() {
        std::process::exit(259);
    }
    std::thread::sleep(Duration::from_secs(30));
}

#[cfg(windows)]
#[test]
fn a_terminated_process_with_exit_code_259_is_not_running() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "liveness_tests::process_probe_helper",
            "--ignored",
        ])
        .env("ACACIA_PROBE_STILL_ACTIVE_EXIT", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(259));
    assert!(!process_is_running(child.id()).unwrap());
}
