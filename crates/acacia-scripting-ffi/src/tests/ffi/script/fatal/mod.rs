use super::*;

#[test]
fn records_reported_fatal_with_context() {
    script_fatal::clear();

    let message = b"PlayerController touched detached storage";
    unsafe {
        acacia_script_report_engine_access_fatal(
            0x1_0000_0002,
            0xabcd,
            EngineAccessViolation::DetachedScript as u32,
            message.as_ptr(),
            message.len() as i32,
        );
    }

    let fatal = script_fatal::take().expect("the FFI must record a fatal");
    assert_eq!(fatal.violation, EngineAccessViolation::DetachedScript);
    assert_eq!(fatal.entity_bits, 0x1_0000_0002);
    assert_eq!(fatal.script_type_id, 0xabcd);
    assert_eq!(fatal.message, "PlayerController touched detached storage");
}

#[test]
fn null_message_is_recorded_as_empty() {
    script_fatal::clear();

    unsafe {
        acacia_script_report_engine_access_fatal(
            0,
            0,
            EngineAccessViolation::OffThread as u32,
            std::ptr::null(),
            0,
        );
    }

    let fatal = script_fatal::take().expect("the FFI must record a fatal");
    assert_eq!(fatal.violation, EngineAccessViolation::OffThread);
    assert!(fatal.message.is_empty());
}
