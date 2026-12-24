fn drain_input_engine_events() -> (Vec<acacia_events::FfiEngineEvent>, Vec<u8>) {
    use acacia_events::{DRAIN_FLAG_ADVANCE_CURSOR, EventBlock, FfiEngineEvent, FfiEngineEventBatchInfo};
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::ffi::events::acacia_events_drain;

    let mut events = vec![FfiEngineEvent::default(); 64];
    let mut arena = vec![0u8; 4096];
    let mut info = FfiEngineEventBatchInfo::default();
    // SAFETY: caller passes writable buffers matching the declared capacities and a valid info pointer.
    let status = unsafe {
        acacia_events_drain(
            EventBlock::INPUT_MASK,
            0,
            0,
            DRAIN_FLAG_ADVANCE_CURSOR,
            events.as_mut_ptr(),
            events.len() as i32,
            arena.as_mut_ptr(),
            arena.len() as i32,
            Out::from(&mut info),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    events.truncate(info.read_count as usize);
    arena.truncate(info.arena_written as usize);
    (events, arena)
}

#[test]
fn engine_event_drain_reports_actuated_after_phase_changes() {
    let (mut world, _) = setup_world_with_action("Jump");
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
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
    crate::common::publish_world_input_events(&mut world);
    enter_world(&mut world, |scope| {
        let (events, arena) = drain_input_engine_events();
        assert!(arena.is_empty());
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event_id, acacia_events::EventId::INPUT_ACTION.0);
        assert_eq!((events[0].flags >> 8) & 0xFF, 1); // Started
        assert_eq!((events[0].flags >> 16) & 0xFF, 0);
        assert_eq!(events[1].event_id, acacia_events::EventId::INPUT_ACTION.0);
        assert_eq!((events[1].flags >> 8) & 0xFF, 2); // Performed
        assert_eq!((events[1].flags >> 16) & 0xFF, 0);
        assert_eq!(events[2].event_id, acacia_events::EventId::INPUT_ACTION_ACTUATED.0);
        assert_eq!((events[2].flags >> 16) & 0xFF, 1);

        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .resolve_current_raw_state(1.0 / 60.0);
            crate::common::publish_world_input_events(world);
        });
        let (held_events, held_arena) = drain_input_engine_events();
        assert!(held_arena.is_empty());
        assert_eq!(held_events.len(), 1);
        assert_eq!(held_events[0].event_id, acacia_events::EventId::INPUT_ACTION_ACTUATED.0);
        assert_eq!((held_events[0].flags >> 16) & 0xFF, 1);
    })
    .expect("no world is bound");
}

#[test]
fn engine_event_drain_excludes_waiting_custom_payloads() {
    let (mut world, action_id) = setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema = {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let schema = input.action_maps.custom_value_schema_hash(type_id);
        input.primary_mut().inject_frame_input(acacia_input::FrameInput {
            delta_actions: Vec::new(),
            actuated: Vec::new(),
            frame: 9,
            timestamp: 0.25,
            actions: vec![
                acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Waiting,
                    value: InputValue::custom(type_id, schema, [9, 9, 9, 9]),
                },
                acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Performed,
                    value: InputValue::custom(type_id, schema, [1, 2, 3, 4]),
                },
            ],
        });
        input.poll_tick(1.0 / 60.0).unwrap();
        schema
    };
    crate::common::publish_world_input_events(&mut world);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_input_engine_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].target_id, action_id);
        assert_eq!(events[0].flags & 0xFF, 255);
        assert_eq!((events[0].flags >> 8) & 0xFF, 2); // Performed
        assert_eq!(events[0].subject_u64, type_id);
        assert_eq!(events[0].u64_aux, schema);
        assert_eq!((events[0].flags >> 24) & 0xFF, 1);
        assert_eq!(events[0].payload_len, 4);
        assert_eq!(
            &arena[events[0].payload_offset as usize..(events[0].payload_offset + events[0].payload_len) as usize],
            &[1, 2, 3, 4]
        );
    })
    .expect("no world is bound");
}

#[test]
fn actuated_custom_payloads_follow_the_phase_payloads() {
    let (mut world, action_id) = setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let type_id = acacia_input::custom_value_type_id("HandJoint");
        let schema = input.action_maps.custom_value_schema_hash(type_id);
        let state = acacia_input::FrameActionState {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: InputValue::custom(type_id, schema, [1, 2, 3, 4]),
        };
        input.primary_mut().inject_frame_input(acacia_input::FrameInput {
            delta_actions: Vec::new(),
            frame: 1,
            timestamp: 0.125,
            actions: vec![state.clone()],
            actuated: vec![state],
        });
        input.poll_tick(0.125).unwrap();
    }
    crate::common::publish_world_input_events(&mut world);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_input_engine_events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_id, acacia_events::EventId::INPUT_ACTION.0);
        assert_eq!(events[1].event_id, acacia_events::EventId::INPUT_ACTION_ACTUATED.0);
        assert_eq!(events.iter().map(|e| e.payload_len).collect::<Vec<_>>(), vec![4, 4]);
        let s0 = &arena[events[0].payload_offset as usize..(events[0].payload_offset + 4) as usize];
        let s1 = &arena[events[1].payload_offset as usize..(events[1].payload_offset + 4) as usize];
        assert_eq!(s0, &[1, 2, 3, 4]);
        assert_eq!(s1, &[1, 2, 3, 4]);
    })
    .expect("no world is bound");
}
