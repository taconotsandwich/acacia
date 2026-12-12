#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::event_loop::pointer_conventions::PointerConventions;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_desktop_platform_answers_a_positive_interval_and_slop() {
    let config = PointerConventions::default().double_click(1.0);
    assert!(config.interval_secs > 0.0, "{config:?}");
    assert!(config.slop_logical > 0.0, "{config:?}");
}
