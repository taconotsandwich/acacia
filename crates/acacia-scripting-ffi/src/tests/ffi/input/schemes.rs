fn declare_test_schemes(input: &mut InputResource, names: &[&str]) {
    input.action_maps.schemes = names
        .iter()
        .enumerate()
        .map(|(index, name)| acacia_input::mapping::ControlScheme {
            name: (*name).to_string(),
            requires: vec!["Keyboard".to_string()],
            default: index == 0,
        })
        .collect();
}

fn scheme_test_world() -> World {
    let mut world = setup_world_with_input();
    declare_test_schemes(
        world.resource_mut::<InputResource>(),
        &["KeyboardMouse", "Gamepad", "Touch"],
    );
    world
}

fn set_test_scheme(name: &str) -> StatusCode {
    // SAFETY: `name` is a borrowed `&str` passed with its byte length, so `acacia_input_set_scheme`
    // reads only bytes the borrow keeps alive for the call.
    unsafe { acacia_input_set_scheme(0, name.as_ptr(), name.len() as i32) }
}

fn read_scheme_batch() -> Vec<(String, String)> {
    let mut required = MaybeUninit::new(0);
    // SAFETY: Both buffers are null, the size query `acacia_input_drain_scheme_changes` documents,
    // so only `required`, a local slot borrowed exclusively, is written.
    let count = unsafe {
        acacia_input_drain_scheme_changes(
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            Some(&mut required),
        )
    };
    if count == 0 {
        return vec![];
    }
    let mut records = vec![
        acacia_scripting_core::FfiSchemeChange {
            previous_offset: 0,
            previous_len: 0,
            current_offset: 0,
            current_len: 0
        };
        count as usize
    ];
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let utf8_len = unsafe { required.assume_init() };
    let mut utf8 = vec![0; utf8_len as usize];
    // SAFETY: `records` holds exactly `count` entries and `utf8` exactly `utf8_len` bytes, and
    // those lengths are the capacities passed, so the export writes only inside these two live
    // vectors.
    let written = unsafe {
        acacia_input_drain_scheme_changes(
            0,
            records.as_mut_ptr(),
            count,
            utf8.as_mut_ptr(),
            utf8_len,
            Some(&mut required),
        )
    };
    assert_eq!(written, count);
    records
        .iter()
        .map(|record| {
            let read = |offset: i32, len: i32| {
                String::from_utf8(utf8[offset as usize..(offset + len) as usize].to_vec()).unwrap()
            };
            (
                read(record.previous_offset, record.previous_len),
                read(record.current_offset, record.current_len),
            )
        })
        .collect()
}

#[test]
fn set_scheme_changes_active_scheme() {
    let mut world = scheme_test_world();
    let (bytes, status, length) = enter_world(&mut world, |_| {
        let status = set_test_scheme("Gamepad");
        let mut bytes = [0; 64];
        let length =
            // SAFETY: `bytes` is a live 64-byte array on this frame and `bytes.len()` is the
            // capacity passed, so the scheme name copy stays inside it.
            unsafe { acacia_input_active_scheme(0, bytes.as_mut_ptr(), bytes.len() as i32) };
        (bytes, status, length)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(&bytes[..length as usize], b"Gamepad");
}

#[test]
fn set_scheme_same_value_is_noop() {
    let mut world = scheme_test_world();
    let (first, second) = enter_world(&mut world, |_| {
        let first = set_test_scheme("Gamepad");
        let second = set_test_scheme("Gamepad");
        (first, second)
    })
    .expect("no world is bound");
    assert_eq!(first, StatusCode::Ok);
    assert_eq!(second, StatusCode::Ok);
    assert_eq!(
        world
            .resource::<InputResource>()
            .primary()
            .pending_scheme_changes
            .len(),
        1
    );
}

#[test]
fn set_scheme_null_ptr_returns_invalid() {
    // SAFETY: A null `scheme_ptr` with length 5 is outside `acacia_input_set_scheme`'s contract
    // (readable bytes or a zero length), but `checked_len` in the shared `utf8` reader returns
    // `ArgError::Null` before any byte is read.
    let status = unsafe { acacia_input_set_scheme(0, std::ptr::null(), 5) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn set_scheme_no_world_returns_error() {
    assert_eq!(set_test_scheme("Gamepad"), StatusCode::InternalError);
}

#[test]
fn undeclared_scheme_name_is_rejected_and_bindings_stay_active() {
    let (mut world, id) = setup_world_with_action("Jump");
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .context_stack
            .push(acacia_input::InputContextDescriptor {
                name: "Test".into(),
                priority: 0,
                map: "Test".into(),
                blocking: acacia_input::InputBlocking::None,
            })
            .unwrap();
        input.drive_keyboard_held(&["Space"]);
        input.resolve_current_raw_state(0.125);
    }
    let status =
        enter_world(&mut world, |_| set_test_scheme("Undeclared")).expect("no world is bound");
    let input = world.resource_mut::<InputResource>();
    input.resolve_current_raw_state(0.125);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(input.primary().active_scheme.is_none());
    assert!(input.primary().pending_scheme_changes.is_empty());
    assert!(
        input
            .primary()
            .intent_log
            .is_pressed(acacia_input::ActionId(id))
    );
}

#[test]
fn scheme_changes_wait_until_the_next_frame_and_drain_once_in_order() {
    let mut world = scheme_test_world();
    let (first, same_frame, second, third) = enter_world(&mut world, |_| {
        let first = set_test_scheme("KeyboardMouse");
        let second = set_test_scheme("Gamepad");
        let third = set_test_scheme("Touch");
        let same_frame = read_scheme_batch();
        (first, same_frame, second, third)
    })
    .expect("no world is bound");
    world
        .resource_mut::<InputResource>()
        .resolve_current_raw_state(0.125);
    let (next_frame, repeated) = enter_world(&mut world, |_| {
        let next_frame = read_scheme_batch();
        let repeated = read_scheme_batch();
        (next_frame, repeated)
    })
    .expect("no world is bound");
    assert_eq!([first, second, third], [StatusCode::Ok; 3]);
    assert!(same_frame.is_empty());
    assert_eq!(
        next_frame,
        [
            ("".into(), "KeyboardMouse".into()),
            ("KeyboardMouse".into(), "Gamepad".into()),
            ("Gamepad".into(), "Touch".into())
        ]
    );
    assert!(repeated.is_empty());
}

#[test]
fn scheme_batch_size_queries_and_short_buffers_do_not_consume_or_truncate_utf8() {
    let long = "\u{524d}".repeat(120);
    let mut world = scheme_test_world();
    declare_test_schemes(
        world.resource_mut::<InputResource>(),
        &["KeyboardMouse", &long],
    );
    let (first, second) = enter_world(&mut world, |_| {
        let first = set_test_scheme("KeyboardMouse");
        let second = set_test_scheme(&long);
        (first, second)
    })
    .expect("no world is bound");
    world
        .resource_mut::<InputResource>()
        .resolve_current_raw_state(0.125);
    let (batch, queried, repeated, too_few_bytes, too_few_records) =
        enter_world(&mut world, |_| {
            let mut required = MaybeUninit::new(0);
            // SAFETY: Null record and UTF-8 buffers make this the documented size query, so the
            // export writes only the local `required` slot.
            let queried = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut required),
                )
            };
            let mut records = [acacia_scripting_core::FfiSchemeChange {
                previous_offset: 0,
                previous_len: 0,
                current_offset: 0,
                current_len: 0,
            }; 2];
            // SAFETY: the slot starts initialized and the export only stores whole values.
            let utf8_len = unsafe { required.assume_init() };
            let mut bytes = vec![0; utf8_len as usize];
            // SAFETY: `records` has two writable entries and only 1 is passed as the capacity, and
            // `bytes` holds exactly `utf8_len` bytes, the UTF-8 capacity passed, so all writes stay
            // in these locals.
            let too_few_records = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    records.as_mut_ptr(),
                    1,
                    bytes.as_mut_ptr(),
                    utf8_len,
                    Some(&mut required),
                )
            };
            // SAFETY: `records` has two entries and 2 is passed; `bytes` holds `utf8_len` bytes and
            // `utf8_len - 1` is passed, a capacity below its length that is not negative because
            // the size query reported two nonempty scheme names.
            let too_few_bytes = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    records.as_mut_ptr(),
                    2,
                    bytes.as_mut_ptr(),
                    utf8_len - 1,
                    Some(&mut required),
                )
            };
            let batch = read_scheme_batch();
            let repeated = read_scheme_batch();
            (batch, queried, repeated, too_few_bytes, too_few_records)
        })
        .expect("no world is bound");
    assert_eq!([first, second], [StatusCode::Ok; 2]);
    assert_eq!([queried, too_few_records, too_few_bytes], [2; 3]);
    assert_eq!(
        batch,
        [
            ("".into(), "KeyboardMouse".into()),
            ("KeyboardMouse".into(), long)
        ]
    );
    assert!(repeated.is_empty());
}

#[test]
fn drain_scheme_changes_without_input_resource_is_empty() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        // SAFETY: Both buffers are null with capacity 0 and no required slot, the size query the
        // contract allows, so the export writes nothing.
        let count = unsafe {
            acacia_input_drain_scheme_changes(
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                None,
            )
        };
        assert_eq!(count, 0);
    })
    .expect("no world is bound");
}
