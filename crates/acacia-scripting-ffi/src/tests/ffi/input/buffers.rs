use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

/// A world whose primary user holds one custom-valued intent for the returned action.
fn world_with_one_intent() -> (World, u64) {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let input = world.resource_mut::<InputResource>();
    let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    input.time = 0.1;
    input
        .primary_mut()
        .intent_log
        .push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::custom(type_id, schema_hash, [9, 8, 7, 6]),
            timestamp: 0.1,
            frame: 1,
            ..Default::default()
        });
    (world, action_id)
}

fn untouched_entry() -> FfiIntentEntry {
    crate::conversions::intent_to_ffi_entry(&acacia_input::ActionIntent::default())
}

#[test]
fn read_history_negative_capacity_names_the_buffer_and_writes_nothing() {
    let (mut world, action_id) = world_with_one_intent();
    set_world_ptr(&mut world as *mut World);
    let mut entry = untouched_entry();
    // SAFETY: `entry` is one writable entry; the export rejects the length first.
    let count = unsafe { acacia_input_read_history(0, action_id, 1.0, &mut entry, -1) };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");
    assert_eq!(entry, untouched_entry());
    clear_world_ptr();
}

#[test]
fn history_and_trace_with_payloads_reject_negative_capacities() {
    let (mut world, action_id) = world_with_one_intent();
    set_world_ptr(&mut world as *mut World);
    let mut entry = untouched_entry();
    let mut payload = [0u8; 4];
    let mut required = MaybeUninit::new(-1);

    // SAFETY: `entry` is one writable entry and `payload` four writable bytes.
    let count = unsafe {
        acacia_input_read_history_with_payloads(
            0,
            action_id,
            1.0,
            &mut entry,
            -1,
            payload.as_mut_ptr(),
            4,
            Some(&mut required),
        )
    };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");

    // SAFETY: as above.
    let count = unsafe {
        acacia_input_read_trace_with_payloads(
            0,
            0,
            &mut entry,
            1,
            payload.as_mut_ptr(),
            -1,
            Some(&mut required),
        )
    };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "payload_ptr: negative length -1");

    assert_eq!(entry, untouched_entry());
    assert_eq!(payload, [0; 4]);
    // SAFETY: the slot starts initialized and the export only stores whole values.
    assert_eq!(unsafe { required.assume_init() }, 0);
    clear_world_ptr();
}

#[test]
fn drain_events_and_fixed_sample_reject_negative_capacities() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    // SAFETY: a null buffer is never written.
    let count = unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), -1) };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");

    // SAFETY: null buffers are never written.
    let count = unsafe {
        acacia_input_drain_events_with_payloads(
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            -1,
            None,
        )
    };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "payload_ptr: negative length -1");

    // SAFETY: null buffers are never written.
    let count = unsafe {
        acacia_input_fixed_reader_sample(
            1,
            std::ptr::null_mut(),
            -1,
            std::ptr::null_mut(),
            0,
            None,
            None,
            None,
        )
    };
    assert_eq!(count, -1);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");
    clear_world_ptr();
}
