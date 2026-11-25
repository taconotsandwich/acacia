use super::*;
use acacia_scripting_core::abi::Out;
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
    enter_world(&mut world, |_| {
        let mut entry = untouched_entry();
        // SAFETY: `entry` is one writable entry; the export rejects the length first.
        let count = unsafe { acacia_input_read_history(0, action_id, 1.0, &mut entry, -1) };
        assert_eq!(count, 0);
        assert_eq!(peek_last_error(), "out_ptr: negative length -1");
        assert_eq!(entry, untouched_entry());
    })
    .expect("no world is bound");
}

#[test]
fn history_and_trace_with_payloads_reject_negative_capacities() {
    let (mut world, action_id) = world_with_one_intent();
    enter_world(&mut world, |_| {
        let mut entry = untouched_entry();
        let mut payload = [0u8; 4];
        let mut required = -1;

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
                Out::from(&mut required),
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
                Out::from(&mut required),
            )
        };
        assert_eq!(count, 0);
        assert_eq!(peek_last_error(), "payload_ptr: negative length -1");

        assert_eq!(entry, untouched_entry());
        assert_eq!(payload, [0; 4]);
        assert_eq!(required, 0);
    })
    .expect("no world is bound");
}

#[test]
fn drain_events_and_fixed_sample_reject_negative_capacities() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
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
                Out::null(),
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
                Out::null(),
                Out::null(),
                Out::null(),
            )
        };
        assert_eq!(count, -1);
        assert_eq!(peek_last_error(), "out_ptr: negative length -1");
    })
    .expect("no world is bound");
}

#[test]
fn strings_name_a_null_pointer_with_a_length() {
    assert_eq!(
        // SAFETY: a null `name_ptr` with length 5 is outside `acacia_input_find_action`'s
        // contract (readable bytes or a zero length), but `checked_len` in the shared `utf8`
        // reader returns `ArgError::Null` for it before any byte is read.
        unsafe { acacia_input_find_action(0, std::ptr::null(), 5) },
        0
    );
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 5");

    // SAFETY: as above.
    let status = unsafe { acacia_input_set_scheme(0, std::ptr::null(), 5) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "scheme_ptr: null pointer with length 5");

    let name = b"Menu";
    // SAFETY: `name` is four readable bytes; the null map is rejected before it is read.
    let id =
        unsafe { acacia_input_push_context(0, name.as_ptr(), 4, 0, std::ptr::null(), 3, 0, 1) };
    assert_eq!(id, u32::MAX);
    assert_eq!(peek_last_error(), "map_ptr: null pointer with length 3");

    // SAFETY: as above.
    let down = unsafe { acacia_input_keyboard_is_down(std::ptr::null(), 3) };
    assert_eq!(down, FfiBool::FALSE);
    assert_eq!(peek_last_error(), "key_ptr: null pointer with length 3");

    // SAFETY: as above.
    let status = unsafe { acacia_input_test_world_load_actions(std::ptr::null(), 2) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "json_ptr: null pointer with length 2");
}

#[test]
fn size_queries_reject_negative_capacities() {
    let negative = "out_ptr: negative length -1";
    // SAFETY: each export rejects the length before it touches the null buffer.
    unsafe {
        assert_eq!(acacia_input_active_scheme(0, std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(acacia_input_device_name(1, std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(
            acacia_input_interned_name(1, 0, std::ptr::null_mut(), -1),
            0
        );
        assert_eq!(peek_last_error(), negative);
        assert_eq!(acacia_input_keyboard_text(std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(acacia_input_user_indices(std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(acacia_input_paired_devices(0, std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(
            acacia_input_device_control_usages(1, 0, std::ptr::null_mut(), -1),
            0
        );
        assert_eq!(peek_last_error(), negative);
        assert_eq!(
            acacia_input_text_composition(std::ptr::null_mut(), -1, Out::null()),
            0
        );
        assert_eq!(peek_last_error(), negative);
        assert_eq!(acacia_input_test_world_haptics(std::ptr::null_mut(), -1), 0);
        assert_eq!(peek_last_error(), negative);
        assert_eq!(
            acacia_input_drain_device_events(
                std::ptr::null_mut(),
                -1,
                std::ptr::null_mut(),
                0,
                Out::null()
            ),
            0
        );
        assert_eq!(peek_last_error(), negative);
        assert_eq!(
            acacia_input_drain_scheme_changes(
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                -1,
                Out::null()
            ),
            0
        );
        assert_eq!(peek_last_error(), "utf8_ptr: negative length -1");
        assert_eq!(
            acacia_input_provider_map_name(1, std::ptr::null_mut(), -1),
            0
        );
        assert_eq!(peek_last_error(), "buffer: negative length -1");
    }
}

#[test]
fn custom_reads_and_override_issues_name_negative_capacities() {
    let mut required = -1;
    // SAFETY: the null buffer is rejected by length before it is touched.
    let status = unsafe {
        acacia_input_get_value_custom(
            0,
            1,
            0,
            0,
            std::ptr::null_mut(),
            -1,
            Out::from(&mut required),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_ptr: negative length -1");

    let mut world = setup_world_with_input();
    let status = enter_world(&mut world, |_| {
        let mut summary = acacia_scripting_core::FfiInputOverrideSummary {
            toml: 0,
            count: 0,
            issues: 0,
        };
        // SAFETY: the empty text is never read; the null issue buffer is rejected by length.
        unsafe {
            acacia_input_binding_overrides_parse(
                std::ptr::null(),
                0,
                Out::from(&mut summary),
                std::ptr::null_mut(),
                -1,
            )
        }
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_issues: negative length -1");
}

#[test]
fn null_empty_strings_read_as_empty() {
    // SAFETY: both strings are null with length 0, which reads as "".
    let id =
        unsafe { acacia_input_push_context(0, std::ptr::null(), 0, 0, std::ptr::null(), 0, 0, 1) };
    assert_eq!(id, u32::MAX);
    assert_eq!(peek_last_error(), "input context requires one map");

    let mut world = setup_world_with_input();
    let status = enter_world(&mut world, |_| {
        // SAFETY: as above.
        unsafe { acacia_input_test_world_declare_scheme(std::ptr::null(), 0) }
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        world.resource::<InputResource>().action_maps.schemes[0].name,
        ""
    );
}
