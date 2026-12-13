use super::*;

#[test]
fn host_log_rename_keeps_open_child_stderr_connected_to_host_pid_file() {
    let dir = tempfile::tempdir().unwrap();
    let staging = staging_log_path(dir.path());
    let stderr = std::fs::File::create(&staging).unwrap();
    let mut child = std::process::Command::new("/bin/sh")
        .args(["-c", "printf 'host-warning-line\\n' >&2"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr)
        .spawn()
        .unwrap();
    let host_pid = child.id();
    let renamed = rename_host_log(staging.clone(), dir.path(), host_pid);
    assert!(child.wait().unwrap().success());
    assert_eq!(renamed, dir.path().join(format!("host-{host_pid}.log")));
    assert!(renamed.exists());
    assert!(!staging.exists());
    let text = std::fs::read_to_string(&renamed).unwrap();
    assert!(text.contains("host-warning-line"), "log contents: {text}");
}
