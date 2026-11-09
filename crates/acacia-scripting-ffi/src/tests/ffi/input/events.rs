#[test]
fn drain_events_reports_actuated_after_phase_changes() {
    let (mut world, _) = setup_world_with_action("Jump");
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .context_stack
            .push(acacia_input::InputContextDescriptor {
                name: "Gameplay".into(),
                priority: 0,
                map: "Test".into(),
                blocking: acacia_input::InputBlocking::None,
            })
            .expect("input context should fit");
        input.drive_keyboard_held(&["Space"]);
        input.resolve_current_raw_state(1.0 / 60.0);
    }
    enter_world(&mut world, |scope| {
        assert_eq!(
            // SAFETY: A null `out_ptr` is the count query `acacia_input_drain_events` documents, so
            // the export writes no events.
            unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), 0) },
            3
        );
        // SAFETY: `FfiActionEvent` is a `repr(C)` struct of integers, floats and
        // `FfiActionPhase(u8)`, and the all-zero bit pattern is a valid value of each (phase 0 is
        // `WAITING`).
        let mut events = vec![unsafe { std::mem::zeroed::<FfiActionEvent>() }; 3];
        assert_eq!(
            // SAFETY: `events` holds three initialized, aligned events and 3 is passed as the
            // capacity, so the copy stays inside the vector.
            unsafe { acacia_input_drain_events(0, events.as_mut_ptr(), 3) },
            3
        );
        assert_eq!(
            events
                .iter()
                .map(|event| event.is_actuated)
                .collect::<Vec<_>>(),
            vec![0, 0, 1]
        );
        assert_eq!(events[0].phase, FfiActionPhase::STARTED);
        assert_eq!(events[1].phase, FfiActionPhase::PERFORMED);
        assert_eq!(events[2].phase, FfiActionPhase::PERFORMED);
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .resolve_current_raw_state(1.0 / 60.0);
        });
        assert_eq!(
            // SAFETY: Null `out_ptr`, which the contract allows, makes this a count query with no
            // writes.
            unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), 0) },
            1
        );
        let mut required = MaybeUninit::new(-1);
        assert_eq!(
            // SAFETY: Both buffers are null, the documented size query, so only the local
            // `required` slot is written.
            unsafe {
                acacia_input_drain_events_with_payloads(
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut required),
                )
            },
            1
        );
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 0);
    })
    .expect("no world is bound");
}

#[test]
fn drain_events_excludes_waiting_custom_payloads_from_counts_and_copies() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let input = world.resource_mut::<InputResource>();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema = input.action_maps.custom_value_schema_hash(type_id);
    input
        .primary_mut()
        .inject_frame_input(acacia_input::FrameInput {
            delta_actions: Vec::new(),
            actuated: Vec::new(),
            frame: 9,
            timestamp: 0.25,
            actions: vec![
                acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Waiting,
                    value: ActionValue::custom(type_id, schema, [9, 9, 9, 9]),
                },
                acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Performed,
                    value: ActionValue::custom(type_id, schema, [1, 2, 3, 4]),
                },
            ],
        });
    input.poll_tick(1.0 / 60.0).unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(
            // SAFETY: With `out_ptr` null the export only counts the pending events and writes
            // nothing.
            unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), 0) },
            1
        );
        let mut required = MaybeUninit::new(-1);
        assert_eq!(
            // SAFETY: Null event and payload buffers make this the size query the contract allows,
            // which writes only `required`.
            unsafe {
                acacia_input_drain_events_with_payloads(
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut required),
                )
            },
            1
        );
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 4);
        // SAFETY: A zeroed `[FfiActionEvent; 1]` is valid: every field is an integer, a float or
        // the `u8` newtype `FfiActionPhase`, whose 0 is `WAITING`.
        let mut events: [FfiActionEvent; 1] = unsafe { std::mem::zeroed() };
        let mut payload = [0; 4];
        assert_eq!(
            // SAFETY: `events` is a one-element array passed with capacity 1, and `payload` a
            // 4-byte array passed with 4, so the copy writes only into these locals.
            unsafe {
                acacia_input_drain_events_with_payloads(
                    0,
                    events.as_mut_ptr(),
                    1,
                    payload.as_mut_ptr(),
                    4,
                    Some(&mut required),
                )
            },
            1
        );
        assert_eq!(events[0].phase, FfiActionPhase::PERFORMED);
        assert_eq!(events[0].payload_offset, 0);
        assert_eq!(events[0].payload_len, 4);
        assert_eq!(payload, [1, 2, 3, 4]);
    })
    .expect("no world is bound");
}

#[test]
fn actuated_custom_payloads_follow_the_phase_payloads() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let input = world.resource_mut::<InputResource>();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema = input.action_maps.custom_value_schema_hash(type_id);
    let state = acacia_input::FrameActionState {
        action_id: ActionId(action_id),
        phase: ActionPhase::Performed,
        value: ActionValue::custom(type_id, schema, [1, 2, 3, 4]),
    };
    input
        .primary_mut()
        .inject_frame_input(acacia_input::FrameInput {
            delta_actions: Vec::new(),
            frame: 1,
            timestamp: 0.125,
            actions: vec![state.clone()],
            actuated: vec![state],
        });
    input.poll_tick(0.125).unwrap();
    enter_world(&mut world, |_| {
        let mut required = MaybeUninit::new(0);
        assert_eq!(
            // SAFETY: Both buffers are null with capacity 0, the size query the contract allows;
            // only `required` is written.
            unsafe {
                acacia_input_drain_events_with_payloads(
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut required),
                )
            },
            2
        );
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 8);
        // SAFETY: A zeroed `FfiActionEvent` is a valid value, since all its fields are plain
        // integers, floats or the `u8` phase newtype, whose 0 is `WAITING`.
        let mut events = vec![unsafe { std::mem::zeroed::<FfiActionEvent>() }; 2];
        let mut payload = vec![0; 8];
        assert_eq!(
            // SAFETY: `events` holds two events and `payload` eight bytes, and those exact counts
            // are the capacities passed, so both copies stay in bounds.
            unsafe {
                acacia_input_drain_events_with_payloads(
                    0,
                    events.as_mut_ptr(),
                    2,
                    payload.as_mut_ptr(),
                    8,
                    Some(&mut required),
                )
            },
            2
        );
        assert_eq!(
            events
                .iter()
                .map(|event| event.is_actuated)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(
            events
                .iter()
                .map(|event| (event.payload_offset, event.payload_len))
                .collect::<Vec<_>>(),
            vec![(0, 4), (4, 4)]
        );
        assert_eq!(payload, vec![1, 2, 3, 4, 1, 2, 3, 4]);
    })
    .expect("no world is bound");
}
