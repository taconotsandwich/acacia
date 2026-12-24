use super::*;
use crate::ffi_types::FfiMonitorInfo;
use acacia_window::engine::report_monitors;
use acacia_window::{MonitorInfo, VideoMode};

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn desk() -> Vec<MonitorInfo> {
    vec![
        MonitorInfo {
            name: "DP-1".to_string(),
            position: Some([0, 0]),
            width: 2560,
            height: 1440,
            scale_factor: 1.5,
            refresh_rate_millihertz: Some(143_856),
            is_primary: true,
            video_modes: vec![mode(1920, 1080, 60_000), mode(2560, 1440, 143_856)],
        },
        MonitorInfo {
            name: "HDMI-A-1".to_string(),
            position: Some([-1920, 120]),
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
            refresh_rate_millihertz: None,
            is_primary: false,
            video_modes: vec![mode(1920, 1080, 60_000)],
        },
    ]
}

/// A platform that keeps its monitors to itself, as Wayland does.
fn compositor_owned() -> Vec<MonitorInfo> {
    vec![MonitorInfo {
        name: "DP-1".to_string(),
        position: None,
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
        refresh_rate_millihertz: Some(60_000),
        is_primary: false,
        video_modes: Vec::new(),
    }]
}

const BLANK: FfiMonitorInfo = FfiMonitorInfo {
    scale_factor: 0.0,
    position_x: 7,
    position_y: 7,
    width: 7,
    height: 7,
    refresh_rate_millihertz: 7,
    video_mode_count: 7,
    has_position: 7,
    is_primary: 7,
};

fn read_name(read: impl Fn(*mut u8, i32) -> i32) -> Result<String, i32> {
    let required = read(std::ptr::null_mut(), 0);
    if required > 0 || required == i32::MIN {
        return Err(required);
    }
    let mut bytes = vec![0_u8; required.unsigned_abs() as usize];
    let written = read(bytes.as_mut_ptr(), bytes.len() as i32);
    if written != -required {
        return Err(written);
    }
    Ok(String::from_utf8(bytes).unwrap())
}

fn monitor_name(index: i32) -> Result<String, i32> {
    // SAFETY: `read_name` passes a null buffer of length zero or a buffer of the length given.
    read_name(|buf, len| unsafe { acacia_window_monitors_get_name(index, buf, len) })
}

fn window_monitor(window_id: u64) -> Result<String, i32> {
    // SAFETY: `read_name` passes a null buffer of length zero or a buffer of the length given.
    read_name(|buf, len| unsafe { acacia_window_get_monitor_by_id(window_id, buf, len) })
}

fn set_monitor(window_id: u64, name: &str) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_window_set_monitor_by_id(window_id, name.as_ptr(), name.len() as i32) }
}

fn monitor_video_mode(index: i32, mode_index: i32) -> Result<(i32, i32, i32), StatusCode> {
    let (mut width, mut height, mut rate) = (7, 7, 7);
    let status = acacia_window_monitors_get_video_mode(
        index,
        mode_index,
        Out::from(&mut width),
        Out::from(&mut height),
        Out::from(&mut rate),
    );
    if status == StatusCode::Ok {
        Ok((width, height, rate))
    } else {
        assert_eq!((width, height, rate), (7, 7, 7));
        Err(status)
    }
}

fn window_video_mode(window_id: u64) -> (u8, (i32, i32, i32)) {
    let (mut width, mut height, mut rate) = (7, 7, 7);
    let found = acacia_window_get_video_mode_by_id(
        window_id,
        Out::from(&mut width),
        Out::from(&mut height),
        Out::from(&mut rate),
    );
    (found, (width, height, rate))
}

#[test]
fn monitors_read_the_list_the_backend_reported() {
    let mut world = setup_world();
    report_monitors(&mut world, desk());
    enter_world(&mut world, |_| {
        let mut generation = 0;
        assert_eq!(
            acacia_window_monitors_get_generation(Out::from(&mut generation)),
            StatusCode::Ok
        );
        assert_eq!(generation, 1);
        assert_eq!(acacia_window_monitors_count(), 2);

        let mut info = BLANK;
        assert_eq!(acacia_window_monitors_get(0, Out::from(&mut info)), StatusCode::Ok);
        assert_eq!(
            info,
            FfiMonitorInfo {
                scale_factor: 1.5,
                position_x: 0,
                position_y: 0,
                width: 2560,
                height: 1440,
                refresh_rate_millihertz: 143_856,
                video_mode_count: 2,
                has_position: 1,
                is_primary: 1,
            }
        );
        assert_eq!(acacia_window_monitors_get(1, Out::from(&mut info)), StatusCode::Ok);
        assert_eq!(
            info,
            FfiMonitorInfo {
                scale_factor: 1.0,
                position_x: -1920,
                position_y: 120,
                width: 1920,
                height: 1080,
                refresh_rate_millihertz: 0,
                video_mode_count: 1,
                has_position: 1,
                is_primary: 0,
            }
        );

        assert_eq!(monitor_name(0).as_deref(), Ok("DP-1"));
        assert_eq!(monitor_name(1).as_deref(), Ok("HDMI-A-1"));
        let mut short = [0_u8; 3];
        // SAFETY: `short` holds `short.len()` writable bytes.
        let written = unsafe { acacia_window_monitors_get_name(1, short.as_mut_ptr(), short.len() as i32) };
        assert_eq!(written, -8);

        assert_eq!(monitor_video_mode(0, 0), Ok((1920, 1080, 60_000)));
        assert_eq!(monitor_video_mode(0, 1), Ok((2560, 1440, 143_856)));
        assert_eq!(monitor_video_mode(1, 0), Ok((1920, 1080, 60_000)));
    })
    .expect("no world is bound");
}

#[test]
fn monitors_refuse_an_index_past_the_list_and_a_null_output() {
    let mut world = setup_world();
    report_monitors(&mut world, desk());
    enter_world(&mut world, |_| {
        let mut info = BLANK;
        for index in [2, -1] {
            assert_eq!(
                acacia_window_monitors_get(index, Out::from(&mut info)),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "monitor index out of range");
            assert_eq!(monitor_name(index), Err(i32::MIN));
            assert_eq!(monitor_video_mode(index, 0), Err(StatusCode::InvalidArgument));
        }
        assert_eq!(info, BLANK);
        for mode_index in [1, -1] {
            assert_eq!(monitor_video_mode(1, mode_index), Err(StatusCode::InvalidArgument));
            assert_eq!(peek_last_error(), "video mode index out of range");
        }

        assert_eq!(acacia_window_monitors_get(0, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_info: null pointer");
        assert_eq!(
            acacia_window_monitors_get_generation(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_generation: null pointer");
        let (mut width, mut height, mut rate) = (7, 7, 7);
        assert_eq!(
            acacia_window_monitors_get_video_mode(0, 0, Out::from(&mut width), Out::null(), Out::from(&mut rate)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_height: null pointer");
        assert_eq!(
            acacia_window_monitors_get_video_mode(0, 0, Out::null(), Out::from(&mut height), Out::from(&mut rate)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_width: null pointer");
        assert_eq!(
            acacia_window_monitors_get_video_mode(0, 0, Out::from(&mut width), Out::from(&mut height), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_refresh_rate_millihertz: null pointer");
        assert_eq!((width, height, rate), (7, 7, 7));
    })
    .expect("no world is bound");
}

#[test]
fn a_world_no_backend_reported_to_lists_no_monitors() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut generation = 7;
        assert_eq!(
            acacia_window_monitors_get_generation(Out::from(&mut generation)),
            StatusCode::Ok
        );
        assert_eq!(generation, 0);
        assert_eq!(acacia_window_monitors_count(), 0);
        let mut info = BLANK;
        assert_eq!(
            acacia_window_monitors_get(0, Out::from(&mut info)),
            StatusCode::InvalidArgument
        );
        assert_eq!(monitor_name(0), Err(i32::MIN));
    })
    .expect("no world is bound");
}

#[test]
fn monitors_fail_with_no_world_bound() {
    let mut generation = 7;
    assert_eq!(
        acacia_window_monitors_get_generation(Out::from(&mut generation)),
        StatusCode::InternalError
    );
    assert_eq!(generation, 7);
    assert_eq!(acacia_window_monitors_count(), -1);
    let mut info = BLANK;
    assert_eq!(
        acacia_window_monitors_get(0, Out::from(&mut info)),
        StatusCode::InternalError
    );
    assert_eq!(peek_last_error(), "no world pointer set");
    assert_eq!(monitor_name(0), Err(i32::MIN));
    assert_eq!(monitor_video_mode(0, 0), Err(StatusCode::InternalError));
}

#[test]
fn a_window_moves_to_a_listed_monitor_and_holds_a_listed_video_mode() {
    let mut world = setup_world();
    report_monitors(&mut world, desk());
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.0;
        assert_eq!(window_monitor(id).as_deref(), Ok(""));
        assert_eq!(window_video_mode(id), (0, (7, 7, 7)));

        assert_eq!(set_monitor(id, "HDMI-A-1"), StatusCode::Ok);
        assert_eq!(window_monitor(id).as_deref(), Ok("HDMI-A-1"));
        assert_eq!(
            acacia_window_set_video_mode_by_id(id, 1920, 1080, 60_000),
            StatusCode::Ok
        );
        assert_eq!(window_video_mode(id), (1, (1920, 1080, 60_000)));
        assert_eq!(acacia_window_get_mode_by_id(id), 2);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                [
                    WindowCommand::SetMonitor {
                        id: PRIMARY_WINDOW_ID,
                        name: "HDMI-A-1".to_string()
                    },
                    WindowCommand::SetVideoMode {
                        id: PRIMARY_WINDOW_ID,
                        mode: mode(1920, 1080, 60_000)
                    },
                ]
            );
            let state = world.resource::<WindowState>().clone();
            assert_eq!(world.resource::<Windows>().primary(), Some(&state));
        });

        assert_eq!(acacia_window_set_mode_by_id(id, 1), StatusCode::Ok);
        assert_eq!(window_video_mode(id), (0, (7, 7, 7)));
        assert_eq!(acacia_window_set_mode_by_id(id, 2), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn a_window_refuses_what_the_monitors_do_not_list() {
    let mut world = setup_world();
    report_monitors(&mut world, desk());
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.0;

        assert_eq!(set_monitor(id, "DP-3"), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "no monitor is named \"DP-3\"");
        assert_eq!(
            acacia_window_set_video_mode_by_id(id, 1280, 720, 60_000),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "the window's monitor lists no video mode 1280x720 at 60000 mHz"
        );
        for (width, height) in [(0, 1080), (1920, 0), (-1920, 1080), (1920, -1080)] {
            assert_eq!(
                acacia_window_set_video_mode_by_id(id, width, height, 60_000),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), "window size must be greater than zero");
        }
        assert_eq!(
            acacia_window_set_video_mode_by_id(id, 1920, 1080, -60_000),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "the window's monitor lists no video mode 1920x1080 at 0 mHz"
        );

        assert_eq!(set_monitor(999, "DP-1"), StatusCode::InvalidHandle);
        assert_eq!(
            acacia_window_set_video_mode_by_id(999, 1920, 1080, 60_000),
            StatusCode::InvalidHandle
        );
        assert_eq!(window_monitor(999), Err(i32::MIN));
        assert_eq!(window_video_mode(999), (FFI_ERROR_BOOL, (7, 7, 7)));

        let invalid = [0xff_u8, 0xfe];
        assert_eq!(
            // SAFETY: `invalid` holds `invalid.len()` readable bytes.
            unsafe { acacia_window_set_monitor_by_id(id, invalid.as_ptr(), invalid.len() as i32) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: a null pointer with a length is the argument under test, and it is refused unread.
            unsafe { acacia_window_set_monitor_by_id(id, std::ptr::null(), 4) },
            StatusCode::InvalidArgument
        );

        let (mut width, mut height, mut rate) = (7, 7, 7);
        assert_eq!(
            acacia_window_get_video_mode_by_id(id, Out::null(), Out::from(&mut height), Out::from(&mut rate)),
            FFI_ERROR_BOOL
        );
        assert_eq!(peek_last_error(), "out_width: null pointer");
        assert_eq!(
            acacia_window_get_video_mode_by_id(id, Out::from(&mut width), Out::from(&mut height), Out::null()),
            FFI_ERROR_BOOL
        );
        assert_eq!(peek_last_error(), "out_refresh_rate_millihertz: null pointer");

        assert_eq!(window_monitor(id).as_deref(), Ok(""));
        assert_eq!(acacia_window_get_mode_by_id(id), 0);
        scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));
    })
    .expect("no world is bound");
}

#[test]
fn a_platform_that_keeps_its_monitors_to_itself_answers_unsupported() {
    let mut world = setup_world();
    report_monitors(&mut world, compositor_owned());
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.0;
        let mut info = BLANK;
        assert_eq!(acacia_window_monitors_get(0, Out::from(&mut info)), StatusCode::Ok);
        assert_eq!((info.has_position, info.video_mode_count, info.is_primary), (0, 0, 0));
        assert_eq!((info.position_x, info.position_y), (0, 0));

        assert_eq!(set_monitor(id, "DP-1"), StatusCode::Unsupported);
        assert_eq!(
            peek_last_error(),
            "the platform does not say where monitor \"DP-1\" is, so only a fullscreen window can move to it"
        );
        assert_eq!(
            acacia_window_set_video_mode_by_id(id, 2560, 1440, 60_000),
            StatusCode::Unsupported
        );
        assert_eq!(
            peek_last_error(),
            "the window's monitor lists no video modes, so it has no exclusive fullscreen"
        );
        assert_eq!(acacia_window_set_mode_by_id(id, 2), StatusCode::Unsupported);
        scope.with_mut(|world| assert!(world.resource::<WindowCommands>().queue.is_empty()));

        assert_eq!(acacia_window_set_mode_by_id(id, 1), StatusCode::Ok);
        assert_eq!(set_monitor(id, "DP-1"), StatusCode::Ok);
        assert_eq!(window_monitor(id).as_deref(), Ok("DP-1"));
    })
    .expect("no world is bound");
}

#[test]
fn a_choice_made_before_the_backend_reports_is_queued_for_it() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = PRIMARY_WINDOW_ID.0;
        assert_eq!(set_monitor(id, "DP-9"), StatusCode::Ok);
        assert_eq!(
            acacia_window_set_video_mode_by_id(id, 3840, 2160, 120_000),
            StatusCode::Ok
        );
        scope.with_mut(|world| assert_eq!(world.resource::<WindowCommands>().queue.len(), 2));
        assert_eq!(window_monitor(id).as_deref(), Ok("DP-9"));
        assert_eq!(window_video_mode(id), (1, (3840, 2160, 120_000)));
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_window_set_video_mode_by_id(PRIMARY_WINDOW_ID.0, 0, 0, 60_000),
        StatusCode::InvalidArgument
    );
}
