use super::*;

unsafe extern "C" fn mock_dispatch_packet(_packet: *mut u8, _len: u32) -> u32 {
    0
}

#[test]
fn bootstrap_failure_reports_managed_exception_text_once() {
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR") };
    assert!(matches!(
        managed_bootstrap_error(-1),
        ScriptingError::LoadFailed(-1)
    ));

    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe {
        std::env::set_var(
            "ACACIA_MANAGED_BOOTSTRAP_ERROR",
            "  System.TypeInitializationException: registration failed\n   at Register()  ",
        )
    };
    assert!(matches!(
        managed_bootstrap_error(-1),
        ScriptingError::ManagedLoadFailed(detail)
            if detail == "System.TypeInitializationException: registration failed\n   at Register()"
    ));
    assert!(std::env::var_os("ACACIA_MANAGED_BOOTSTRAP_ERROR").is_none());
}

#[test]
fn dispatcher_from_mock_ptrs_all_some() {
    let d = ScriptDispatcher {
        dispatch_packet: Some(mock_dispatch_packet),
    };
    assert!(d.dispatch_packet.is_some());
}
