use super::*;

/// The error kept by a refused call, as C# splits it: its type and number.
fn refused() -> (u32, u32) {
    let error = acacia_input_last_error();
    (error >> 8, error & 0xff)
}

#[test]
fn a_refused_call_keeps_the_error_of_its_own_type_until_it_is_read() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_remove_user(0), StatusCode::InvalidArgument);
        assert_eq!(refused(), (1, 1));
        assert_eq!(refused(), (0, 0));
        assert_eq!(acacia_input_pair_device(0, 7), StatusCode::InvalidHandle);
        assert_eq!(refused(), (1, 3));
        // SAFETY: the empty scheme name is null with a length of zero.
        assert_eq!(unsafe { acacia_input_binding_count(99, 1, std::ptr::null(), 0) }, -1);
        assert_eq!(refused(), (2, 0));
        // SAFETY: both empty names are null with a length of zero.
        let context = unsafe { acacia_input_push_context(0, std::ptr::null(), 0, 0, std::ptr::null(), 0, 0, 0) };
        assert_eq!(context, u32::MAX);
        assert_eq!(refused(), (3, 0));
        assert_eq!(acacia_input_user_rumble(0, 2.0, 0.0, 1.0), StatusCode::InvalidArgument);
        assert_eq!(refused(), (4, 1));
        assert_eq!(acacia_input_user_rumble(0, 0.5, 0.5, -1.0), StatusCode::InvalidArgument);
        assert_eq!(refused(), (4, 2));
        assert_eq!(acacia_input_user_rumble(99, 0.5, 0.5, 1.0), StatusCode::InvalidHandle);
        assert_eq!(refused(), (4, 0));
        assert_eq!(acacia_input_text_session_end(99), StatusCode::InvalidHandle);
        assert_eq!(refused(), (5, 1));
    });
}

#[test]
fn a_query_about_a_missing_user_keeps_no_error() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_user_is_valid(99), FfiBool::FALSE);
        assert_eq!(refused(), (0, 0));
    });
}
