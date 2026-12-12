use acacia_window::WindowDoubleClickConfig;

use crate::event_loop::pointer_conventions::{CONTEXT_MENU_ON_PRESS, platform_double_click};

#[test]
fn only_windows_opens_a_context_menu_as_the_button_comes_up() {
    assert_eq!(CONTEXT_MENU_ON_PRESS, !cfg!(target_os = "windows"));
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "ios")))]
#[test]
fn a_platform_that_keeps_its_setting_out_of_reach_takes_the_common_default() {
    for scale in [1.0, 2.0] {
        assert_eq!(platform_double_click(scale), WindowDoubleClickConfig::default());
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_desktop_platform_answers_a_positive_interval_and_slop() {
    let config = platform_double_click(1.0);
    assert!(config.interval_secs > 0.0, "{config:?}");
    assert!(config.slop_logical > 0.0, "{config:?}");
}
