#[test]
fn user_ffi_reads_never_fall_back_to_primary_for_invalid_or_removed_users() {
    let (mut world, action) = setup_world_with_action("Jump");
    let secondary = {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action),
                phase: ActionPhase::Performed,
                value: ActionValue::Bool(true),
                timestamp: 0.0,
                frame: 0,
                ..Default::default()
            });
        input.add_user().unwrap().index().unwrap() as i32
    };
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_is_pressed(0, action), FfiBool::TRUE);
        assert_eq!(acacia_input_is_pressed(secondary, action), FfiBool::FALSE);
        for invalid in [-1, 99] {
            let mut value = MaybeUninit::new(12.0);
            assert_eq!(
                acacia_input_get_value(invalid, action, Some(&mut value)),
                StatusCode::InvalidHandle
            );
            // SAFETY: the slot starts initialized and the export only stores whole values.
            assert_eq!(unsafe { value.assume_init() }, 0.0);
            assert_eq!(acacia_input_is_pressed(invalid, action), FfiBool::FALSE);
            assert_eq!(acacia_input_action_value_kind(invalid, action), 0);
            assert_eq!(
                acacia_input_pop_context(invalid, 0),
                StatusCode::InvalidHandle
            );
        }
        assert_eq!(acacia_input_remove_user(secondary), StatusCode::Ok);
        let mut value = MaybeUninit::new(12.0);
        assert_eq!(
            acacia_input_get_value(secondary, action, Some(&mut value)),
            StatusCode::InvalidHandle
        );
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { value.assume_init() }, 0.0);
        assert_eq!(acacia_input_user_is_valid(secondary), FfiBool::FALSE);
        assert_eq!(acacia_input_is_pressed(0, action), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn user_ffi_contexts_and_pairing_are_scoped_to_the_requested_user() {
    let mut world = setup_world_with_input();
    world.resource_mut::<InputResource>().set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    enter_world(&mut world, |_| {
        let first = acacia_input_add_user();
        let second = acacia_input_add_user();
        assert_eq!((first, second), (1, 2));
        let name = b"Gameplay";
        // SAFETY: `name` borrows the static literal `Gameplay`, passed as both the context and map
        // name with its exact length, so both reads stay in bounds.
        let context = unsafe {
            acacia_input_push_context(
                first,
                name.as_ptr(),
                name.len() as i32,
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                1,
            )
        };
        assert_eq!(context, 0);
        assert_eq!(
            acacia_input_pop_context(second, context),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_pop_context(first, context), StatusCode::Ok);
        assert_eq!(acacia_input_pair_device(first, 0), StatusCode::Ok);
        assert_eq!(
            // SAFETY: A null `out_ptr` is the count query `acacia_input_paired_devices` documents,
            // so no device handles are written.
            unsafe { acacia_input_paired_devices(first, std::ptr::null_mut(), 0) },
            1
        );
        assert_eq!(acacia_input_pair_device(second, 0), StatusCode::Ok);
        assert_eq!(
            // SAFETY: As the contract allows, `out_ptr` is null here, so the export only counts the
            // devices still paired to `first`.
            unsafe { acacia_input_paired_devices(first, std::ptr::null_mut(), 0) },
            0
        );
        let mut devices = [99];
        assert_eq!(
            // SAFETY: `devices` is a live one-element `u32` array on this frame and 1 is passed as
            // the capacity, so the export writes at most that slot.
            unsafe { acacia_input_paired_devices(second, devices.as_mut_ptr(), 1) },
            1
        );
        assert_eq!(devices, [0]);
        assert_eq!(acacia_input_remove_user(0), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_remove_user(first), StatusCode::Ok);
        let mut indices = [-1; 3];
        assert_eq!(
            // SAFETY: `indices` is a live three-element `i32` array and 3 is passed as
            // `out_capacity`, so `acacia_input_user_indices` writes at most those slots.
            unsafe { acacia_input_user_indices(indices.as_mut_ptr(), 3) },
            2
        );
        assert_eq!(&indices[..2], &[0, second]);
    })
    .expect("no world is bound");
}
