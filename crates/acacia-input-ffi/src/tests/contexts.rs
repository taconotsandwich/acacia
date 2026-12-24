#[test]
fn push_context_no_world_returns_max() {
    let name = b"test";
    // SAFETY: `name` borrows the static 4-byte literal `test` and is passed as both the context
    // name and the map name, each with its exact length, so the export reads only those bytes.
    let id = unsafe {
        acacia_input_push_context(
            0,
            name.as_ptr(),
            name.len() as i32,
            0,
            name.as_ptr(),
            name.len() as i32,
            0,
            1,
        )
    };
    assert_eq!(id, u32::MAX);
}

#[test]
fn push_pop_context_round_trip() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let name = b"gameplay";
        let maps = b"Gameplay";
        // SAFETY: `name` and `maps` borrow static 8-byte literals and each is passed with its own
        // `len()`, so both UTF-8 reads stay inside them.
        let id = unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                maps.as_ptr(),
                maps.len() as i32,
                0,
                1,
            )
        };
        assert_ne!(id, u32::MAX);
        assert_eq!(acacia_input_pop_context(0, id), StatusCode::Ok);
    })
    .expect("no world is bound");
}

fn push_session_context(user_index: i32, name: &[u8], session: u64) -> u32 {
    let map = b"Gameplay";
    // SAFETY: `name` is a borrowed slice and `map` a static literal, each passed with its own
    // `len()`, so the export reads only bytes these borrows keep alive for the call.
    unsafe {
        acacia_input_push_context(
            user_index,
            name.as_ptr(),
            name.len() as i32,
            0,
            map.as_ptr(),
            map.len() as i32,
            0,
            session,
        )
    }
}

#[test]
fn pop_session_contexts_pops_only_that_session() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let first = push_session_context(0, b"menu", 1);
        let second = push_session_context(0, b"hud", 1);
        let next = push_session_context(0, b"pause", 2);
        assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::Ok);
        assert_eq!(
            acacia_input_pop_context(0, first),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_pop_context(0, second),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_pop_context(0, next), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn pop_session_contexts_pops_that_session_for_every_user() {
    let mut world = setup_world_with_input();
    let other = InputState::of_mut(&mut world.resource_mut::<Input>())
        .add_user()
        .unwrap()
        .index()
        .unwrap() as i32;
    enter_world(&mut world, |_| {
        let primary = push_session_context(0, b"menu", 1);
        let secondary = push_session_context(other, b"menu", 1);
        let kept = push_session_context(other, b"hud", 2);
        assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::Ok);
        assert_eq!(
            acacia_input_pop_context(0, primary),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_pop_context(other, secondary),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_pop_context(other, kept), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn context_is_active_until_popped_or_its_session_ends() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let popped = push_session_context(0, b"menu", 1);
        let ended = push_session_context(0, b"hud", 2);
        assert_eq!(acacia_input_context_is_active(0, popped), FfiBool::TRUE);
        assert_eq!(acacia_input_context_is_active(1, popped), FfiBool::FALSE);
        assert_eq!(acacia_input_pop_context(0, popped), StatusCode::Ok);
        assert_eq!(acacia_input_context_is_active(0, popped), FfiBool::FALSE);
        assert_eq!(acacia_input_pop_session_contexts(2), StatusCode::Ok);
        assert_eq!(acacia_input_context_is_active(0, ended), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn pop_session_contexts_no_world_returns_error() {
    assert_eq!(
        acacia_input_pop_session_contexts(1),
        StatusCode::InternalError
    );
}

#[test]
fn pop_context_no_world_returns_error() {
    assert_eq!(acacia_input_pop_context(0, 0), StatusCode::InternalError);
}

#[test]
fn pop_context_unknown_id_returns_invalid() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_input_pop_context(0, 999),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

// --- frame ---

#[test]
fn get_frame_number_no_world_returns_zero() {
    assert_eq!(acacia_input_get_frame_number(), 0);
}

#[test]
fn get_frame_delta_no_world_returns_zero() {
    assert_eq!(acacia_input_get_frame_delta(), 0.0);
}

#[test]
fn frame_time_reports_the_last_delta_instead_of_accumulated_time() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .poll_tick(0.25)
        .unwrap();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .poll_tick(0.125)
        .unwrap();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_get_frame_delta(), 0.125);
        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .poll_tick(0.0)
                .unwrap();
        });
        assert_eq!(acacia_input_get_frame_delta(), 0.0);
        scope.with_mut(|world| assert_eq!(InputState::of(&world.resource::<Input>()).time, 0.375));
    })
    .expect("no world is bound");
}

#[test]
fn push_context_rejects_invalid_blocking_without_mutating_the_stack() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        let name = b"Gameplay";
        // SAFETY: `name` borrows the static literal `Gameplay` and is passed as both strings with
        // its exact length; the invalid blocking value 255 is a plain `u8` the export validates.
        let id = unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                name.as_ptr(),
                name.len() as i32,
                255,
                1,
            )
        };
        assert_eq!(id, u32::MAX);
        scope.with_mut(|world| {
            assert!(
                InputState::of(&world.resource::<Input>())
                    .primary()
                    .context_stack
                    .is_empty()
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn context_capacity_error_does_not_abort_and_pop_restores_capacity() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        let name = b"Gameplay";
        // SAFETY: Each call passes `name`, a borrow of the static literal `Gameplay`, as both
        // strings with its exact length, so every read is in bounds however often `push` runs.
        let push = || unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                name.as_ptr(),
                name.len() as i32,
                1,
                1,
            )
        };
        for id in 0..64 {
            assert_eq!(push(), id);
        }
        assert_eq!(push(), u32::MAX);
        scope.with_mut(|world| {
            assert_eq!(
                InputState::of(&world.resource::<Input>())
                    .primary()
                    .context_stack
                    .len(),
                64
            );
        });
        assert_eq!(acacia_input_pop_context(0, 0), StatusCode::Ok);
        assert_eq!(push(), 64);
    })
    .expect("no world is bound");
}
