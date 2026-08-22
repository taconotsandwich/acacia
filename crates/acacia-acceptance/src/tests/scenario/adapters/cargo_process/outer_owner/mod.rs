use super::*;

const BOUNDARY: &str = "sealed-process-test";

fn parent_of(pid: i32) -> Result<i32, String> {
    match pid {
        73 => Ok(52),
        52 => Ok(41),
        41 => Ok(7),
        7 => Ok(1),
        _ => Err(format!("unexpected test PID {pid}")),
    }
}

#[test]
fn unix_owner_requires_marker_ancestor_and_owned_process_group() {
    let valid = OsStr::new("acacia-verify-41-2-3");
    assert_eq!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, parent_of, |_| Ok(true)).unwrap(),
        41
    );
    assert!(
        validate_unix_observation(BOUNDARY, None, 73, 52, parent_of, |_| Ok(true))
            .unwrap_err()
            .contains("requires the Unix verifier process marker")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 70, parent_of, |_| Ok(true))
            .unwrap_err()
            .contains("group leader PID 70 is not a live ancestor")
    );
    let unrelated = OsStr::new("acacia-verify-99-2-3");
    assert!(
        validate_unix_observation(BOUNDARY, Some(unrelated), 73, 52, parent_of, |_| Ok(true))
            .unwrap_err()
            .contains("is not a live ancestor")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, parent_of, |_| Ok(false))
            .unwrap_err()
            .contains("is not the acacia-dev verifier executable")
    );
    let owner_as_group = OsStr::new("acacia-verify-52-2-3");
    assert!(
        validate_unix_observation(BOUNDARY, Some(owner_as_group), 73, 52, parent_of, |_| Ok(
            true
        ),)
        .unwrap_err()
        .contains("is not owned below verifier")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 7, parent_of, |_| Ok(true))
            .unwrap_err()
            .contains("is not owned below verifier")
    );
    assert!(verifier_executable_name(OsStr::new("acacia-dev")));
    assert!(verifier_executable_name(OsStr::new("acacia-dev (deleted)")));
    assert!(!verifier_executable_name(OsStr::new("cargo")));
    assert!(!verifier_executable_name(OsStr::new("acacia-dev-old")));
    assert!(!verifier_executable_name(OsStr::new("cargo (deleted)")));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_process_accessors_observe_the_current_process() {
    let process = unsafe { libc::getpid() };
    assert_eq!(parent_pid(process).unwrap(), unsafe { libc::getppid() });
    assert!(!owner_is_acacia_dev(process).unwrap());
}
