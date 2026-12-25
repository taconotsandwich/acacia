use super::*;

#[test]
fn grab_requests_queue_for_backend_fallback_without_changing_applied_state() {
    let mut world = setup_world();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_set_cursor_visible_by_id(0, 0), StatusCode::Unsupported);
        for mode in [1, 2] {
            assert_eq!(acacia_window_set_cursor_lock_mode_by_id(0, mode), StatusCode::Ok);
        }
        scope.with_mut(|world| assert_eq!(world.resource::<WindowCommands>().queue.len(), 2));
        scope.with_mut(|world| assert!(world.resource::<WindowState>().cursor_visible));
        scope.with_mut(|world| {
            assert_eq!(world.resource::<WindowState>().cursor_grab, CursorLockMode::None);
        });
        assert_eq!(acacia_window_set_cursor_visible_by_id(0, 1), StatusCode::Ok);
        assert_eq!(acacia_window_set_cursor_lock_mode_by_id(0, 0), StatusCode::Ok);
        assert_eq!(
            acacia_window_set_cursor_lock_mode_by_id(999, 1),
            StatusCode::InvalidHandle
        );
    })
    .expect("no world is bound");
}

/// The visibility a window reports is whether its pointer shows: one whose
/// shape is `Hidden` does not, though the window is asked to show it.
#[test]
fn a_pointer_with_the_hidden_shape_reads_as_not_visible() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_is_cursor_visible_by_id(0), 1);
        let mut take = |icon| scope.with_mut(|world| world.resource_mut::<WindowState>().cursor_icon = icon);
        take(CursorIcon::Hidden);
        assert_eq!(acacia_window_is_cursor_visible_by_id(0), 0);
        take(CursorIcon::Text);
        assert_eq!(acacia_window_is_cursor_visible_by_id(0), 1);
    })
    .expect("no world is bound");
}

#[test]
fn unsupported_creation_does_not_publish_a_window_id_or_command() {
    let mut world = setup_world();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        let mut descriptor = tool_descriptor();
        let mut id = u64::MAX;
        for (click_through, visible, lock) in [(1, 1, 0), (0, 0, 0)] {
            descriptor.click_through = click_through;
            descriptor.cursor_visible = visible;
            descriptor.cursor_lock_mode = lock;
            assert_eq!(
                create(b"Tool", &descriptor, Out::from(&mut id)),
                StatusCode::Unsupported
            );
            assert_eq!(id, u64::MAX);
            scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
            assert_eq!(acacia_window_count(), 1);
        }
        descriptor.cursor_visible = 1;
        descriptor.cursor_lock_mode = 1;
        assert_eq!(create(b"Tool", &descriptor, Out::from(&mut id)), StatusCode::Ok);
        assert_eq!(acacia_window_count(), 2);
        assert_eq!(acacia_window_get_cursor_lock_mode_by_id(id), 0);
    })
    .expect("no world is bound");
}
