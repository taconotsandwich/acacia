/// Samples `reader` through the export and returns its count, overrun flag and
/// required payload size, storing the tick it reports in `tick`.
///
/// # Safety
///
/// `output` is null or points to `capacity` writable samples, and `payload` is
/// null or points to `payload_capacity` writable bytes, both valid for the call.
unsafe fn u8_ffi_sample(
    reader: u64,
    output: *mut acacia_scripting_core::FfiFixedActionSample,
    capacity: i32,
    payload: *mut u8,
    payload_capacity: i32,
    tick: &mut u32,
) -> (i32, u8, i32) {
    let mut tick_slot = MaybeUninit::new(*tick);
    let mut overrun = MaybeUninit::new(0);
    let mut required = MaybeUninit::new(0);
    // SAFETY: `output` with `capacity` and `payload` with `payload_capacity` are handed through
    // unchanged from this function's contract, which is the export's own; the tick, overrun and
    // required slots are live MaybeUninit locals borrowed for the call.
    let count = unsafe {
        acacia_input_fixed_reader_sample(
            reader,
            output,
            capacity,
            payload,
            payload_capacity,
            Some(&mut tick_slot),
            Some(&mut overrun),
            Some(&mut required),
        )
    };
    // SAFETY: the slots start initialized and the export only stores whole values.
    unsafe {
        *tick = tick_slot.assume_init();
        (count, overrun.assume_init(), required.assume_init())
    }
}

#[test]
fn fixed_reader_ffi_uses_world_tick_and_size_queries_do_not_consume() {
    let (mut world, action) = setup_world_with_action("Jump");
    let map = world.resource::<InputResource>().action_maps.maps["Test"].map_id;
    world.insert_resource(acacia_ecs::FixedTimestep {
        tick_count: u64::from(u32::MAX) + 8,
        ..Default::default()
    });
    let input = world.resource_mut::<InputResource>();
    input
        .primary_mut()
        .context_stack
        .push(acacia_input::InputContextDescriptor {
            name: "Test".into(),
            map: "Test".into(),
            priority: 0,
            blocking: acacia_input::InputBlocking::None,
        })
        .unwrap();
    enter_world(&mut world, |scope| {
        let first = acacia_input_fixed_reader_create(0, map.0);
        let second = acacia_input_fixed_reader_create(0, map.0);
        assert!(first != 0 && second != 0 && first != second);
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .drive_keyboard_held(&["Space"]);
        });
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .resolve_current_raw_state(0.125);
        });
        let mut tick = 0;
        assert_eq!(
            // SAFETY: Both buffers are null with zero capacity, which the contract of
            // `u8_ffi_sample` allows.
            unsafe {
                u8_ffi_sample(
                    first,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            },
            (1, 0, 0)
        );
        assert_eq!(tick, 7);
        let mut output =
            std::mem::MaybeUninit::<acacia_scripting_core::FfiFixedActionSample>::uninit();
        assert_eq!(
            // SAFETY: `output` is a live MaybeUninit sample on this frame passed with capacity 0,
            // so nothing may be written through it, and the payload is null with zero capacity.
            unsafe {
                u8_ffi_sample(
                    first,
                    output.as_mut_ptr(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            }
            .0,
            1
        );
        assert_eq!(
            // SAFETY: `output` is a live MaybeUninit sample on this frame, writable for the one
            // sample its capacity 1 allows, and the payload is null with zero capacity.
            unsafe {
                u8_ffi_sample(
                    first,
                    output.as_mut_ptr(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            }
            .0,
            1
        );
        // SAFETY: The sample just above passed `output` as a one-sample buffer with capacity 1; the
        // reader reported one sample of the Button action `Jump`, which needs no payload bytes, so
        // the export did not return early and wrote this slot with `MaybeUninit::write`.
        let output = unsafe { output.assume_init() };
        assert_eq!(output.action_id, action);
        assert_eq!(output.button_flags, 3);
        assert_eq!(output.press_count, 1);
        let mut next =
            std::mem::MaybeUninit::<acacia_scripting_core::FfiFixedActionSample>::uninit();
        assert_eq!(
            // SAFETY: `next` is a live MaybeUninit sample on this frame, writable for the one
            // sample its capacity 1 allows, and the payload is null with zero capacity.
            unsafe {
                u8_ffi_sample(
                    first,
                    next.as_mut_ptr(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            }
            .0,
            1
        );
        // SAFETY: The sample above wrote `next`: its capacity 1 covers the one reported Button
        // sample, which needs no payload bytes, so the export reached its copy loop.
        assert_eq!(unsafe { next.assume_init() }.button_flags, 1);
        assert_eq!(
            // SAFETY: `next` is a live MaybeUninit sample on this frame, writable for the one
            // sample its capacity 1 allows, and the payload is null with zero capacity.
            unsafe {
                u8_ffi_sample(
                    second,
                    next.as_mut_ptr(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            }
            .0,
            1
        );
        // SAFETY: `next` was written again by the `second` reader's sample above, whose capacity 1
        // covers its one Button sample, so it holds a whole `FfiFixedActionSample`.
        assert_eq!(unsafe { next.assume_init() }.button_flags, 3);
        assert_eq!(acacia_input_fixed_reader_release(first), FfiBool::TRUE);
        assert_eq!(
            // SAFETY: Both buffers are null with zero capacity, which the contract of
            // `u8_ffi_sample` allows.
            unsafe {
                u8_ffi_sample(
                    first,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            }
            .0,
            -1
        );
        assert_eq!(acacia_input_fixed_reader_create(99, map.0), 0);
    })
    .expect("no world is bound");
}

/// The tick is the one C# reads as `Time.FixedTickCount`: zero without a fixed
/// clock, rather than a failed sample.
#[test]
fn fixed_reader_ffi_samples_tick_zero_without_a_fixed_clock() {
    let (mut world, _) = setup_world_with_action("Jump");
    let map = world.resource::<InputResource>().action_maps.maps["Test"].map_id;
    enter_world(&mut world, |_| {
        let reader = acacia_input_fixed_reader_create(0, map.0);
        assert_ne!(reader, 0);
        let mut output =
            std::mem::MaybeUninit::<acacia_scripting_core::FfiFixedActionSample>::uninit();
        let mut tick = u32::MAX;
        assert_eq!(
            // SAFETY: `output` is a live MaybeUninit sample on this frame, writable for the one
            // sample its capacity 1 allows, and the payload is null with zero capacity.
            unsafe {
                u8_ffi_sample(
                    reader,
                    output.as_mut_ptr(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut tick
                )
            },
            (1, 0, 0)
        );
        assert_eq!(tick, 0);
        assert_eq!(acacia_input_fixed_reader_release(reader), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn fixed_reader_ffi_preserves_custom_payloads_and_does_not_consume_small_buffers() {
    let (mut world, action) =
        setup_world_with_typed_value_action("Packed", "PassThrough", Some("PackedValue"));
    world.insert_resource(acacia_ecs::FixedTimestep {
        tick_count: 42,
        ..Default::default()
    });
    let input = world.resource_mut::<InputResource>();
    let map = input.action_maps.maps["Test"].map_id;
    input
        .primary_mut()
        .context_stack
        .push(acacia_input::InputContextDescriptor {
            name: "Test".into(),
            map: "Test".into(),
            priority: 0,
            blocking: acacia_input::InputBlocking::None,
        })
        .unwrap();
    let reader = input
        .allocate_fixed_reader(input.primary_user(), map)
        .unwrap();
    let value = input.action_maps.value_schemas[&acacia_input::custom_value_type_id("PackedValue")]
        .value(vec![1, 0, 1, 0]);
    input
        .inject_frame_input(
            input.primary_user(),
            acacia_input::FrameInput {
                delta_actions: Vec::new(),
                frame: 1,
                timestamp: 0.125,
                actions: Vec::new(),
                actuated: vec![acacia_input::snapshot::FrameActionState {
                    action_id: ActionId(action),
                    phase: ActionPhase::Performed,
                    value,
                }],
            },
        )
        .unwrap();
    input.poll_tick(0.125).unwrap();
    enter_world(&mut world, |_| {
        let mut output =
            std::mem::MaybeUninit::<acacia_scripting_core::FfiFixedActionSample>::uninit();
        let mut payload = [0; 4];
        let mut tick = 0;
        assert_eq!(
            // SAFETY: `output` is a live MaybeUninit sample writable for its capacity 1, and
            // `payload` is a live 4-byte array on this frame passed with capacity 3, which stays
            // inside it.
            unsafe {
                u8_ffi_sample(
                    reader,
                    output.as_mut_ptr(),
                    1,
                    payload.as_mut_ptr(),
                    3,
                    &mut tick
                )
            },
            (1, 0, 4)
        );
        assert_eq!(payload, [0; 4]);
        assert_eq!(
            // SAFETY: `output` is a live MaybeUninit sample writable for its capacity 1, and
            // `payload` is a live 4-byte array on this frame passed with its full length 4 as the
            // capacity.
            unsafe {
                u8_ffi_sample(
                    reader,
                    output.as_mut_ptr(),
                    1,
                    payload.as_mut_ptr(),
                    4,
                    &mut tick
                )
            },
            (1, 0, 4)
        );
        assert_eq!(payload, [1, 0, 1, 0]);
        // SAFETY: The second sample passed `output` with capacity 1 and a payload buffer of 4
        // bytes, meeting the reported 4-byte requirement, so the export copied the sample into
        // `output`; only the first call, with 3 bytes, returned early.
        let output = unsafe { output.assume_init() };
        assert_eq!(output.value.payload_len, 4);
        assert_eq!(output.payload_offset, 0);
        assert_eq!(tick, 42);
    })
    .expect("no world is bound");
}

#[test]
fn fixed_payload_size_rejects_totals_that_cannot_be_represented() {
    assert_eq!(super::fixed::checked_payload_size([0, 4, 12]), Some(16));
    assert_eq!(
        super::fixed::checked_payload_size([i32::MAX as usize, 0]),
        Some(i32::MAX)
    );
    assert_eq!(
        super::fixed::checked_payload_size([i32::MAX as usize, 1]),
        None
    );
    assert_eq!(super::fixed::checked_payload_size([usize::MAX, 1]), None);
}
