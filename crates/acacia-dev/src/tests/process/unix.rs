use super::*;

#[test]
fn signalling_our_own_process_reports_a_delivered_signal() {
    let reach = signal_target(std::process::id() as i32, 0).expect("probe our own process");

    assert_eq!(reach, SignalReach::Delivered);
}

#[test]
fn a_vacant_process_number_is_disowned_rather_than_reported_as_an_error() {
    let reach = signal_target(i32::MAX, 0).expect("probe a number no process can hold");

    assert_eq!(reach, SignalReach::Disowned);
}

// A recycled process number can land on a process owned by another user, and
// the cleanup proof must treat that as gone instead of tainting the run: the
// verifier's own descendants always share its real user id, so a refusal is
// proof the number is no longer ours.
#[test]
fn permission_denied_is_disowned_rather_than_reported_as_an_error() {
    let reach = signal_error(io::Error::from_raw_os_error(libc::EPERM))
        .expect("a kernel permission refusal disowns the process");
    assert_eq!(reach, SignalReach::Disowned);
}

#[test]
fn an_unexpected_signal_failure_is_preserved() {
    let error = signal_error(io::Error::from_raw_os_error(libc::EINVAL))
        .expect_err("invalid signal arguments must remain an error");
    assert_eq!(error.raw_os_error(), Some(libc::EINVAL));
}
