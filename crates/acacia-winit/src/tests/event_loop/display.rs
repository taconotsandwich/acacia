use acacia_app::WindowMode;
use acacia_core::engine::window_id_from_raw;
use acacia_window::{MonitorInfo, VideoMode, WindowCommand};

use crate::event_loop::display::{
    AskedDisplay, MonitorMove, asked_displays, centred_on, current_video_mode, deepest_mode, monitor_move,
};

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn monitor(refresh_rate_millihertz: Option<u32>, video_modes: Vec<VideoMode>) -> MonitorInfo {
    let mut monitor = MonitorInfo::default();
    [monitor.width, monitor.height] = [2560, 1440];
    monitor.refresh_rate_millihertz = refresh_rate_millihertz;
    monitor.video_modes = video_modes;
    monitor
}

#[test]
fn the_current_mode_is_the_one_of_the_monitors_size_nearest_its_rate() {
    let modes = vec![
        mode(1920, 1080, 143_900),
        mode(2560, 1440, 59_951),
        mode(2560, 1440, 119_998),
        mode(2560, 1440, 143_912),
        mode(3840, 2160, 144_000),
    ];

    assert_eq!(
        current_video_mode(&monitor(Some(144_000), modes.clone())),
        Some(mode(2560, 1440, 143_912))
    );
    assert_eq!(
        current_video_mode(&monitor(Some(60_000), modes.clone())),
        Some(mode(2560, 1440, 59_951))
    );
    assert_eq!(
        current_video_mode(&monitor(Some(100_000), modes)),
        Some(mode(2560, 1440, 119_998))
    );
}

#[test]
fn a_monitor_that_states_no_rate_is_taken_at_its_fastest() {
    let modes = vec![
        mode(2560, 1440, 59_951),
        mode(2560, 1440, 143_912),
        mode(2560, 1440, 119_998),
        mode(3840, 2160, 240_000),
    ];

    assert_eq!(
        current_video_mode(&monitor(None, modes)),
        Some(mode(2560, 1440, 143_912))
    );
}

#[test]
fn a_monitor_that_lists_no_mode_of_its_size_answers_with_its_largest() {
    let modes = vec![mode(1280, 720, 60_000), mode(1920, 1080, 60_000)];

    assert_eq!(
        current_video_mode(&monitor(Some(60_000), modes)),
        Some(mode(1920, 1080, 60_000))
    );
    assert_eq!(current_video_mode(&monitor(Some(60_000), Vec::new())), None);
}

#[test]
fn a_mode_is_taken_at_its_greatest_bit_depth() {
    let wanted = mode(1920, 1080, 60_000);
    let modes = [
        (mode(1920, 1080, 59_940), 32),
        (wanted, 16),
        (wanted, 32),
        (wanted, 24),
        (mode(2560, 1440, 60_000), 48),
    ];

    assert_eq!(deepest_mode(&modes, wanted), Some(2));
    assert_eq!(deepest_mode(&modes, mode(2560, 1440, 60_000)), Some(4));
    assert_eq!(deepest_mode(&modes, mode(1920, 1080, 75_000)), None);
    assert_eq!(deepest_mode(&[], wanted), None);
}

#[test]
fn a_window_is_centred_on_the_monitor_it_moves_to() {
    assert_eq!(centred_on([0, 0], [1920, 1080], [1280, 720]), [320, 180]);
    assert_eq!(centred_on([-2560, 300], [2560, 1440], [1281, 721]), [-1921, 659]);
}

#[test]
fn a_window_larger_than_the_monitor_starts_at_its_corner() {
    assert_eq!(centred_on([1920, -200], [1280, 720], [1600, 900]), [1920, -200]);
    assert_eq!(centred_on([1920, -200], [1280, 720], [1600, 600]), [1920, -140]);
}

#[test]
fn a_batch_asks_one_display_of_each_window_whatever_the_order() {
    let (main, map) = (window_id_from_raw(0), window_id_from_raw(3));
    let to = |id, name: &str| WindowCommand::SetMonitor {
        id,
        name: name.to_string(),
    };
    let fullscreen = |id, mode| WindowCommand::SetFullscreen { id, mode };
    let borderless_on = |name: &str| AskedDisplay {
        mode: Some(WindowMode::Borderless),
        monitor: Some(name.to_string()),
    };

    let monitor_first = asked_displays(&[to(main, "DP-2"), fullscreen(main, WindowMode::Borderless)]);
    let mode_first = asked_displays(&[fullscreen(main, WindowMode::Borderless), to(main, "DP-2")]);
    assert_eq!(monitor_first, mode_first);
    assert_eq!(monitor_first[&main], borderless_on("DP-2"));

    let both = asked_displays(&[
        to(main, "DP-1"),
        to(map, "HDMI-1"),
        fullscreen(main, WindowMode::Windowed),
        WindowCommand::Focus {
            id: window_id_from_raw(7),
        },
        fullscreen(main, WindowMode::Borderless),
        WindowCommand::SetVideoMode {
            id: map,
            mode: mode(1920, 1080, 60_000),
        },
        to(main, "DP-2"),
    ]);
    assert_eq!(both.len(), 2);
    assert_eq!(both[&main], borderless_on("DP-2"));
    assert_eq!(
        both[&map],
        AskedDisplay {
            mode: Some(WindowMode::Exclusive),
            monitor: Some("HDMI-1".to_string()),
        }
    );
}

#[test]
fn a_batch_that_asks_nothing_of_a_display_names_no_window() {
    let id = window_id_from_raw(0);
    let commands = [
        WindowCommand::Focus { id },
        WindowCommand::SetMaximized { id, maximized: true },
    ];

    assert!(asked_displays(&commands).is_empty());
    assert!(asked_displays(&[]).is_empty());
}

#[test]
fn a_fullscreen_mode_asked_for_beside_a_monitor_takes_the_window_there() {
    for held in [WindowMode::Windowed, WindowMode::Borderless, WindowMode::Exclusive] {
        for positions in [true, false] {
            for asked in [WindowMode::Borderless, WindowMode::Exclusive] {
                assert_eq!(monitor_move(Some(asked), held, positions), MonitorMove::WithMode);
            }
        }
    }
}

#[test]
fn a_fullscreen_window_covers_the_monitor_it_is_moved_to() {
    for held in [WindowMode::Borderless, WindowMode::Exclusive] {
        for positions in [true, false] {
            assert_eq!(monitor_move(None, held, positions), MonitorMove::Cover);
        }
    }
}

#[test]
fn a_window_out_of_fullscreen_is_centred_where_the_platform_says_where_monitors_are() {
    assert_eq!(monitor_move(None, WindowMode::Windowed, true), MonitorMove::Centre);
    assert_eq!(monitor_move(None, WindowMode::Windowed, false), MonitorMove::Refuse);
    for held in [WindowMode::Windowed, WindowMode::Borderless, WindowMode::Exclusive] {
        let leaving = Some(WindowMode::Windowed);
        assert_eq!(monitor_move(leaving, held, true), MonitorMove::Centre);
        assert_eq!(monitor_move(leaving, held, false), MonitorMove::Refuse);
    }
}
