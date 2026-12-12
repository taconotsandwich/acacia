use acacia_window::WindowDoubleClickConfig;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::event_loop::pointer_conventions::native_double_click;
use crate::event_loop::pointer_conventions::{DoubleClickSetting, PointerConventions, android_double_click};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_desktop_platform_answers_a_positive_interval_and_slop() {
    let config = native_double_click().at(1.0);
    assert!(config.interval_secs > 0.0, "{config:?}");
    assert!(config.slop_logical > 0.0, "{config:?}");
}

#[test]
fn conventions_not_yet_read_hold_the_common_default() {
    for scale in [1.0, 2.0] {
        assert_eq!(
            PointerConventions::default().double_click(scale),
            WindowDoubleClickConfig::default()
        );
    }
}

#[test]
fn a_physical_drift_limit_counts_fewer_logical_pixels_at_a_larger_scale() {
    let physical = DoubleClickSetting {
        interval_secs: 0.4,
        slop: 8.0,
        physical: true,
    };
    assert_eq!(
        physical.at(2.0),
        WindowDoubleClickConfig {
            interval_secs: 0.4,
            slop_logical: 4.0,
        }
    );
    assert_eq!(physical.at(1.0).slop_logical, 8.0);

    let logical = DoubleClickSetting::logical(WindowDoubleClickConfig {
        interval_secs: 0.3,
        slop_logical: 6.0,
    });
    for scale in [1.0, 2.0] {
        assert_eq!(
            logical.at(scale),
            WindowDoubleClickConfig {
                interval_secs: 0.3,
                slop_logical: 6.0,
            }
        );
    }
}

#[test]
fn android_counts_its_double_tap_slop_in_physical_pixels() {
    assert_eq!(
        android_double_click(300, 100).at(2.0),
        WindowDoubleClickConfig {
            interval_secs: 0.3,
            slop_logical: 50.0,
        }
    );
    // Values that are no limits keep the common ones.
    assert_eq!(android_double_click(0, -1), DoubleClickSetting::default());
    assert_eq!(
        android_double_click(-5, 24).at(1.0),
        WindowDoubleClickConfig {
            slop_logical: 24.0,
            ..WindowDoubleClickConfig::default()
        }
    );
}
