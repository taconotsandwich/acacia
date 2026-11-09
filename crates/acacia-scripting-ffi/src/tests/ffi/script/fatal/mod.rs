use super::*;

#[test]
fn records_reported_fatal_with_context() {
    script_fatal::clear();

    let message = b"PlayerController touched detached storage";
    // SAFETY: `message` is a 41-byte static byte string, so `message_ptr` points to `message_len`
    // initialized bytes for the whole call as the `# Safety` contract requires, and that length
    // fits in i32.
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

    // SAFETY: the `# Safety` contract explicitly allows a null `message_ptr`; with a null pointer
    // and length 0 the export records an empty message without reading any memory.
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
