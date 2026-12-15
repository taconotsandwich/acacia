use super::*;

#[test]
fn a_context_menu_point_is_flipped_into_muda_s_unflipped_view() {
    // muda flips the point by the view's height again, so a menu asked for
    // 40 px below the top of a 600 px view opens 40 px below its top.
    assert_eq!(appkit_context_menu_position([120.0, 40.0], 600.0), [120.0, 560.0]);
    assert_eq!(appkit_context_menu_position([0.0, 600.0], 600.0), [0.0, 0.0]);
}

#[test]
fn window_handle_error_wraps_as_context_menu_source() {
    use std::sync::Arc;

    let error = acacia_window::WindowContextMenuError::WindowHandle(Arc::new(
        winit::raw_window_handle::HandleError::Unavailable,
    ));
    let source = std::error::Error::source(&error).expect("WindowHandle carries HandleError source");
    assert!(matches!(
        source.downcast_ref::<winit::raw_window_handle::HandleError>(),
        Some(winit::raw_window_handle::HandleError::Unavailable)
    ));
}
