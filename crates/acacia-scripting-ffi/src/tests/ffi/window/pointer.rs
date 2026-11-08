use super::*;

#[test]
fn grab_requests_queue_for_backend_fallback_without_changing_applied_state() {
    let mut world = setup_world();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_window_set_cursor_visible_by_id(0, 0),
            StatusCode::Unsupported
        );
        for mode in [1, 2] {
            assert_eq!(
                acacia_window_set_cursor_lock_mode_by_id(0, mode),
                StatusCode::Ok
            );
        }
        scope.with_mut(|world| assert_eq!(world.resource::<WindowCommands>().queue.len(), 2));
        scope.with_mut(|world| assert!(world.resource::<WindowState>().cursor_visible));
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowState>().cursor_grab,
                CursorLockMode::None
            );
        });
        assert_eq!(acacia_window_set_cursor_visible_by_id(0, 1), StatusCode::Ok);
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(999, 1),
            StatusCode::InvalidHandle
        );
    })
    .expect("no world is bound");
}

#[test]
fn unsupported_creation_does_not_publish_a_window_id_or_command() {
    let mut world = setup_world();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        let mut descriptor = tool_descriptor(b"Tool");
        let mut id = MaybeUninit::new(u64::MAX);
        for (click_through, visible, lock) in [(1, 1, 0), (0, 0, 0)] {
            descriptor.click_through = click_through;
            descriptor.cursor_visible = visible;
            descriptor.cursor_lock_mode = lock;
            assert_eq!(
                // SAFETY: `descriptor.title_ptr` spans `title_len` readable bytes.
                unsafe { acacia_window_create(Some(&descriptor), Some(&mut id)) },
                StatusCode::Unsupported
            );
            // SAFETY: the slot was initialized before the call, and the export
            // only ever writes an initialized id into it.
            assert_eq!(unsafe { id.assume_init() }, u64::MAX);
            scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
            assert_eq!(acacia_windows_count(), 1);
        }
        descriptor.cursor_visible = 1;
        descriptor.cursor_lock_mode = 1;
        assert_eq!(
            // SAFETY: `descriptor.title_ptr` spans `title_len` readable bytes.
            unsafe { acacia_window_create(Some(&descriptor), Some(&mut id)) },
            StatusCode::Ok
        );
        // SAFETY: the export returned Ok, so it wrote the slot.
        let id = unsafe { id.assume_init() };
        assert_eq!(acacia_windows_count(), 2);
        assert_eq!(acacia_window_get_cursor_lock_mode_by_id(id), 0);
    })
    .expect("no world is bound");
}
