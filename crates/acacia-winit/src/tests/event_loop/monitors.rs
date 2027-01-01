use acacia_core::Vector2Int;
use acacia_window::VideoMode;

use crate::event_loop::monitors::{MonitorPlatform, ReportedMonitor, list_monitors, unique_names};

const DESKTOP: MonitorPlatform = MonitorPlatform {
    positions: true,
    exclusive_fullscreen: true,
};

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn reported(name: Option<&str>) -> ReportedMonitor {
    ReportedMonitor {
        name: name.map(str::to_string),
        position: [1920, -120],
        size: [2560, 1440],
        scale_factor: 1.5,
        refresh_rate_millihertz: Some(143_998),
        is_primary: true,
        video_modes: vec![mode(2560, 1440, 143_998), mode(1920, 1080, 60_000)],
    }
}

fn names(reported: &[Option<&str>]) -> Vec<String> {
    unique_names(reported.iter().copied())
}

#[test]
fn a_monitor_is_listed_as_the_platform_reports_it() {
    let listed = list_monitors(vec![reported(Some("DP-1"))], DESKTOP);

    assert_eq!(listed.len(), 1);
    let monitor = &listed[0];
    assert_eq!(monitor.name, "DP-1");
    assert_eq!(monitor.position, Some(Vector2Int::new(1920, -120)));
    assert_eq!((monitor.width, monitor.height), (2560, 1440));
    assert_eq!(monitor.scale_factor, 1.5);
    assert_eq!(monitor.refresh_rate_millihertz, Some(143_998));
    assert!(monitor.is_primary);
    assert_eq!(
        monitor.video_modes,
        [mode(1920, 1080, 60_000), mode(2560, 1440, 143_998)]
    );
}

#[test]
fn video_modes_are_listed_smallest_first_and_once_for_every_bit_depth() {
    let monitor = ReportedMonitor {
        video_modes: vec![
            mode(1920, 1080, 60_000),
            mode(1280, 720, 60_000),
            mode(1920, 1080, 60_000),
            mode(1920, 1080, 59_940),
            mode(1280, 1024, 75_000),
        ],
        ..reported(Some("DP-1"))
    };

    let listed = list_monitors(vec![monitor], DESKTOP);

    assert_eq!(
        listed[0].video_modes,
        [
            mode(1280, 720, 60_000),
            mode(1280, 1024, 75_000),
            mode(1920, 1080, 59_940),
            mode(1920, 1080, 60_000),
        ]
    );
}

#[test]
fn a_platform_without_positions_or_exclusive_fullscreen_lists_neither() {
    let platform = MonitorPlatform {
        positions: false,
        exclusive_fullscreen: false,
    };

    let listed = list_monitors(vec![reported(Some("DP-1"))], platform);

    assert_eq!(listed[0].position, None);
    assert!(listed[0].video_modes.is_empty());
    assert_eq!((listed[0].width, listed[0].height), (2560, 1440));
    assert_eq!(listed[0].refresh_rate_millihertz, Some(143_998));
}

#[test]
fn wayland_keeps_positions_and_video_modes_to_the_compositor() {
    assert_eq!(
        MonitorPlatform::new(true),
        MonitorPlatform {
            positions: false,
            exclusive_fullscreen: false,
        }
    );
    assert_eq!(MonitorPlatform::new(false), DESKTOP);
}

#[test]
fn the_list_keeps_the_platforms_order() {
    let listed = list_monitors(vec![reported(Some("HDMI-1")), reported(Some("DP-1"))], DESKTOP);

    assert_eq!(listed[0].name, "HDMI-1");
    assert_eq!(listed[1].name, "DP-1");
}

#[test]
fn a_name_another_monitor_has_gets_its_place_among_them() {
    assert_eq!(
        names(&[
            Some("Monitor #4251"),
            Some("DP-1"),
            Some("Monitor #4251"),
            Some("Monitor #4251")
        ]),
        ["Monitor #4251", "DP-1", "Monitor #4251 (2)", "Monitor #4251 (3)"]
    );
}

#[test]
fn a_numbered_name_the_platform_already_uses_is_stepped_over() {
    assert_eq!(names(&[Some("A (2)"), Some("A"), Some("A")]), ["A (2)", "A", "A (3)"]);
}

#[test]
fn a_monitor_the_platform_leaves_unnamed_is_still_named() {
    assert_eq!(
        names(&[None, Some("  "), Some(" DP-1 ")]),
        ["Monitor", "Monitor (2)", "DP-1"]
    );
}
