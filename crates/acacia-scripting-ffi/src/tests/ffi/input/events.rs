#[test]
fn drain_events_omits_waiting_and_unchanged_actions() {
    let (mut world, _) = setup_world_with_action("Jump");
    {
        let input = world.resource_mut::<InputResource>();
        input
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
    set_world_ptr(&mut world as *mut World);
    assert_eq!(
        unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) },
        2
    );
    world
        .resource_mut::<InputResource>()
        .resolve_current_raw_state(1.0 / 60.0);
    assert_eq!(
        unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) },
        0
    );
    let mut required = -1;
    assert_eq!(
        unsafe {
            acacia_input_drain_events_with_payloads(
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        },
        0
    );
    assert_eq!(required, 0);
    clear_world_ptr();
}

#[test]
fn drain_events_excludes_waiting_custom_payloads_from_counts_and_copies() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let input = world.resource_mut::<InputResource>();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema = input.action_maps.custom_value_schema_hash(type_id);
    input.inject_frame_input(acacia_input::FrameInput {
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
    set_world_ptr(&mut world as *mut World);
    assert_eq!(
        unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) },
        1
    );
    let mut required = -1;
    assert_eq!(
        unsafe {
            acacia_input_drain_events_with_payloads(
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                &mut required,
            )
        },
        1
    );
    assert_eq!(required, 4);
    let mut events: [FfiActionEvent; 1] = unsafe { std::mem::zeroed() };
    let mut payload = [0; 4];
    assert_eq!(
        unsafe {
            acacia_input_drain_events_with_payloads(
                events.as_mut_ptr(),
                1,
                payload.as_mut_ptr(),
                4,
                &mut required,
            )
        },
        1
    );
    assert_eq!(events[0].phase, FfiActionPhase::PERFORMED);
    assert_eq!(events[0].payload_offset, 0);
    assert_eq!(events[0].payload_len, 4);
    assert_eq!(payload, [1, 2, 3, 4]);
    clear_world_ptr();
}
