use super::*;

unsafe extern "C" fn mock_dispatch_packet(_packet: *mut u8, _len: u32) -> u32 {
    0
}

/// Behavior change 8: the managed bootstrap reports its failure through the
/// export, and the host reads it from the slot instead of the environment.
#[test]
fn bootstrap_failure_reports_managed_exception_text_once() {
    acacia_scripting_core::bootstrap_error::take();
    assert!(matches!(
        managed_bootstrap_error(-1),
        ScriptingError::LoadFailed(-1)
    ));

    let message = "  System.TypeInitializationException: registration failed\n   at Register()  ";
    // SAFETY: `message` is a live UTF-8 buffer of its length.
    unsafe {
        acacia_scripting_core::bootstrap_error::acacia_managed_report_bootstrap_error(
            message.as_ptr(),
            message.len() as i32,
        )
    };
    assert!(matches!(
        managed_bootstrap_error(-1),
        ScriptingError::ManagedLoadFailed(detail)
            if detail == "System.TypeInitializationException: registration failed\n   at Register()"
    ));
    assert!(matches!(
        managed_bootstrap_error(-1),
        ScriptingError::LoadFailed(-1)
    ));
}

#[test]
fn dispatcher_from_mock_ptrs_all_some() {
    let d = ScriptDispatcher {
        dispatch_packet: Some(mock_dispatch_packet),
    };
    assert!(d.dispatch_packet.is_some());
}
