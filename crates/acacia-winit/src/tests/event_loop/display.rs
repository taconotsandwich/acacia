use acacia_window::{MonitorInfo, VideoMode};

use crate::event_loop::display::{centred_on, current_video_mode, deepest_mode};

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn monitor(refresh_rate_millihertz: Option<u32>, video_modes: Vec<VideoMode>) -> MonitorInfo {
    MonitorInfo {
        name: "DP-1".to_string(),
        position: Some([0, 0]),
        width: 2560,
        height: 1440,
        scale_factor: 1.0,
        refresh_rate_millihertz,
        is_primary: true,
        video_modes,
    }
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
