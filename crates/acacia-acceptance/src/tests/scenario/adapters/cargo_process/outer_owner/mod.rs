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
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, parent_of).unwrap(),
        41
    );
    assert!(
        validate_unix_observation(BOUNDARY, None, 73, 52, parent_of)
            .unwrap_err()
            .contains("requires the Unix verifier process marker")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 70, parent_of)
            .unwrap_err()
            .contains("group leader PID 70 is not a live ancestor")
    );
    let unrelated = OsStr::new("acacia-verify-99-2-3");
    assert!(
        validate_unix_observation(BOUNDARY, Some(unrelated), 73, 52, parent_of)
            .unwrap_err()
            .contains("is not a live ancestor")
    );
    let owner_as_group = OsStr::new("acacia-verify-52-2-3");
    assert!(
        validate_unix_observation(BOUNDARY, Some(owner_as_group), 73, 52, parent_of)
            .unwrap_err()
            .contains("is not owned below verifier")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 7, parent_of)
            .unwrap_err()
            .contains("is not owned below verifier")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_process_accessors_observe_the_current_process() {
    // SAFETY: getpid takes no arguments, touches no memory and cannot fail.
    let process = unsafe { libc::getpid() };
    // SAFETY: getppid takes no arguments, touches no memory and cannot fail.
    assert_eq!(parent_pid(process).unwrap(), unsafe { libc::getppid() });
}

fn namespace_parent_of(pid: i32) -> Result<i32, String> {
    if pid == 7 { Ok(0) } else { parent_of(pid) }
}

#[test]
fn namespace_boundary_requires_complete_outer_ownership() {
    let valid = OsStr::new("acacia-verify-41-2-3");
    for group in [73, 52] {
        assert_eq!(
            validate_unix_observation(BOUNDARY, Some(valid), 73, group, namespace_parent_of)
                .unwrap(),
            41
        );
    }
    for (marker, group) in [
        ("acacia-verify-99-2-3", 52),
        ("acacia-verify-41-2-3", 70),
        ("acacia-verify-41-2-3", 41),
        ("acacia-verify-41-2-3", 7),
    ] {
        assert!(
            validate_unix_observation(
                BOUNDARY,
                Some(OsStr::new(marker)),
                73,
                group,
                namespace_parent_of
            )
            .unwrap_err()
            .contains("invalid parent PID 0")
        );
    }
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, |_| Ok(0))
            .unwrap_err()
            .contains("invalid parent PID 0")
    );
}

#[test]
fn namespace_boundary_does_not_hide_broken_ancestry() {
    let valid = OsStr::new("acacia-verify-41-2-3");
    for terminal in [73, 52, 7] {
        assert!(
            validate_unix_observation(BOUNDARY, Some(valid), 73, 52, |pid| {
                if pid == 7 {
                    Ok(terminal)
                } else {
                    parent_of(pid)
                }
            })
            .unwrap_err()
            .contains("invalid parent PID")
        );
    }
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, |pid| {
            if pid == 7 {
                Err("ancestry unavailable".into())
            } else {
                parent_of(pid)
            }
        })
        .unwrap_err()
        .contains("ancestry unavailable")
    );
    assert!(
        validate_unix_observation(BOUNDARY, Some(valid), 73, 52, |pid| {
            match pid {
                73 => Ok(52),
                52 => Ok(41),
                41 => Ok(100),
                _ => Ok(pid + 1),
            }
        })
        .unwrap_err()
        .contains("ancestry exceeded")
    );
}
