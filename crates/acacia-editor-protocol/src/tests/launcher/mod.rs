use std::fs;
use std::sync::Arc;

use super::*;

#[test]
fn try_acquire_lock_is_exclusive_until_dropped() {
    let temp = tempfile::tempdir().unwrap();
    let lock_path = temp.path().join("state").join(LAUNCHER_LOCK_FILE);

    let first = try_acquire_lock(&lock_path).unwrap();
    assert!(first.is_some());
    assert!(try_acquire_lock(&lock_path).unwrap().is_none());

    drop(first);
    assert!(try_acquire_lock(&lock_path).unwrap().is_some());
}

#[cfg(unix)]
fn job_reply(status: &str) -> String {
    crate::encode_response_or_fallback(&crate::EditorHostResponse::success(Some(
        crate::EditorHostValue::from_json(serde_json::json!({ "status": status })),
    )))
}

#[cfg(unix)]
#[test]
fn focus_runs_the_focus_route_and_tells_when_no_launcher_answers() {
    let temp = tempfile::tempdir().unwrap();
    let socket_path = temp.path().join(LAUNCHER_SOCKET_FILE);

    assert!(!focus(&socket_path).unwrap());

    fs::write(&socket_path, b"stale").unwrap();
    assert!(!focus(&socket_path).unwrap());
    fs::remove_file(&socket_path).unwrap();

    let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
    let guard = crate::control::spawn(socket_path.clone(), {
        let lines = Arc::clone(&lines);
        move |line, _| {
            lines.lock().unwrap().push(line.to_owned());
            job_reply("succeeded")
        }
    })
    .unwrap();

    assert!(focus(&socket_path).unwrap());
    assert!(focus(&socket_path).unwrap());
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let request = crate::decode_request(&lines[0]).unwrap();
    assert_eq!(request.api, crate::routes::api::AGENTIC_RUN);
    assert_eq!(
        serde_json::to_value(&request.arguments).unwrap(),
        serde_json::json!({"operation": "Acacia.Launcher.Focus", "args": {}})
    );
    drop(lines);

    drop(guard);
    assert!(!socket_path.exists());
    assert!(!focus(&socket_path).unwrap());
}

#[cfg(unix)]
#[test]
fn focus_is_false_when_the_launcher_did_not_run_the_route() {
    let temp = tempfile::tempdir().unwrap();
    let socket_path = temp.path().join(LAUNCHER_SOCKET_FILE);
    let _guard = crate::control::spawn(socket_path.clone(), |_, _| job_reply("failed")).unwrap();
    assert!(!focus(&socket_path).unwrap());
}

#[cfg(unix)]
#[test]
fn focus_with_open_files_sends_paths_in_focus_arguments() {
    let temp = tempfile::tempdir().unwrap();
    let socket_path = temp.path().join(LAUNCHER_SOCKET_FILE);
    let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
    let _guard = crate::control::spawn(socket_path.clone(), {
        let lines = Arc::clone(&lines);
        move |line, _| {
            lines.lock().unwrap().push(line.to_owned());
            job_reply("succeeded")
        }
    })
    .unwrap();

    let paths = vec![PathBuf::from("/tmp/alpha/alpha.acaprj")];
    assert!(focus_with_open_files(&socket_path, &paths).unwrap());
    let lines = lines.lock().unwrap();
    let request = crate::decode_request(&lines[0]).unwrap();
    assert_eq!(
        serde_json::to_value(&request.arguments).unwrap(),
        serde_json::json!({
            "operation": "Acacia.Launcher.Focus",
            "args": {"openFiles": ["/tmp/alpha/alpha.acaprj"]}
        })
    );
}
