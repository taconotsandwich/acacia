use acacia_app::WindowMode;
use acacia_core::{Vector2Int, WindowId};
use acacia_ecs::World;

use super::*;
use crate::engine::{report_monitors, write_window};
use crate::{MonitorInfo, PRIMARY_WINDOW_ID, WindowCommands, Windows};

const ID: WindowId = PRIMARY_WINDOW_ID;

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn monitor(name: &str, is_primary: bool, video_modes: Vec<VideoMode>) -> MonitorInfo {
    MonitorInfo {
        name: name.to_string(),
        position: Some(Vector2Int::ZERO),
        width: 1920,
        height: 1080,
        scale_factor: 1.0,
        refresh_rate_millihertz: Some(60_000),
        is_primary,
        video_modes,
    }
}

/// A desk with a wide primary monitor and a second one that lists other modes.
fn desk() -> Vec<MonitorInfo> {
    vec![
        monitor("DP-1", true, vec![mode(1920, 1080, 60_000), mode(2560, 1440, 144_000)]),
        monitor("HDMI-1", false, vec![mode(1280, 720, 60_000)]),
    ]
}

/// What a platform lists that says neither where its monitors are nor lets a
/// window switch their modes.
fn compositor_owned() -> Vec<MonitorInfo> {
    vec![MonitorInfo {
        position: None,
        ..monitor("DP-1", false, Vec::new())
    }]
}

fn world(list: Option<Vec<MonitorInfo>>, state: WindowState) -> World {
    let mut world = World::new();
    world.insert_resource(Windows::from_primary(state.clone()));
    world.insert_resource(state);
    world.insert_resource(WindowCommands::default());
    if let Some(list) = list {
        report_monitors(&mut world, list);
    }
    world
}

fn check(world: &World, command: &WindowCommand) -> Result<(), WindowError> {
    let monitors = world.get_resource::<Monitors>();
    check_monitor_command(monitors.as_deref(), &world.resource::<WindowState>(), command)
}

fn set_monitor(name: &str) -> WindowCommand {
    WindowCommand::SetMonitor {
        id: ID,
        name: name.to_string(),
    }
}

fn set_video_mode(mode: VideoMode) -> WindowCommand {
    WindowCommand::SetVideoMode { id: ID, mode }
}

fn set_fullscreen(mode: WindowMode) -> WindowCommand {
    WindowCommand::SetFullscreen { id: ID, mode }
}

fn on(monitor: &str, fullscreen: WindowMode) -> WindowState {
    WindowState {
        monitor: Some(monitor.to_string()),
        fullscreen,
        ..WindowState::default()
    }
}

#[test]
fn before_a_backend_reports_every_request_is_taken_as_asked() {
    for world in [world(None, WindowState::default()), {
        let mut world = world(None, WindowState::default());
        world.insert_resource(Monitors::default());
        world
    }] {
        assert_eq!(check(&world, &set_monitor("DP-7")), Ok(()));
        assert_eq!(check(&world, &set_video_mode(mode(640, 480, 60_000))), Ok(()));
        assert_eq!(check(&world, &set_fullscreen(WindowMode::Exclusive)), Ok(()));
    }
}

#[test]
fn a_window_moves_only_to_a_monitor_the_list_has() {
    let world = world(Some(desk()), WindowState::default());

    assert_eq!(check(&world, &set_monitor("HDMI-1")), Ok(()));
    assert_eq!(
        check(&world, &set_monitor("HDMI-2")),
        Err(WindowError::UnknownMonitor("HDMI-2".to_string()))
    );
    assert_eq!(
        check(&world, &set_monitor("")),
        Err(WindowError::UnknownMonitor(String::new()))
    );
}

#[test]
fn a_report_that_lists_nothing_refuses_every_monitor_and_exclusive_fullscreen() {
    let world = world(Some(Vec::new()), WindowState::default());

    assert_eq!(
        check(&world, &set_monitor("DP-1")),
        Err(WindowError::UnknownMonitor("DP-1".to_string()))
    );
    assert_eq!(
        check(&world, &set_video_mode(mode(1920, 1080, 60_000))),
        Err(WindowError::UnsupportedExclusiveFullscreen)
    );
    assert_eq!(
        check(&world, &set_fullscreen(WindowMode::Exclusive)),
        Err(WindowError::UnsupportedExclusiveFullscreen)
    );
    assert_eq!(check(&world, &set_fullscreen(WindowMode::Borderless)), Ok(()));
}

#[test]
fn only_a_fullscreen_window_moves_to_a_monitor_without_a_position() {
    let windowed = world(Some(compositor_owned()), on("DP-1", WindowMode::Windowed));
    let borderless = world(Some(compositor_owned()), on("DP-1", WindowMode::Borderless));

    assert_eq!(
        check(&windowed, &set_monitor("DP-1")),
        Err(WindowError::UnknownMonitorPosition("DP-1".to_string()))
    );
    assert_eq!(check(&borderless, &set_monitor("DP-1")), Ok(()));
}

#[test]
fn a_video_mode_must_be_one_the_windows_monitor_lists() {
    let world = world(Some(desk()), on("HDMI-1", WindowMode::Windowed));

    assert_eq!(check(&world, &set_video_mode(mode(1280, 720, 60_000))), Ok(()));
    assert_eq!(
        check(&world, &set_video_mode(mode(2560, 1440, 144_000))),
        Err(WindowError::UnsupportedVideoMode(mode(2560, 1440, 144_000)))
    );
    assert_eq!(
        check(&world, &set_video_mode(mode(1280, 720, 59_940))),
        Err(WindowError::UnsupportedVideoMode(mode(1280, 720, 59_940)))
    );
}

#[test]
fn a_window_whose_monitor_is_not_known_is_judged_on_the_primary_one() {
    let unknown = world(Some(desk()), WindowState::default());
    let gone = world(Some(desk()), on("DP-9", WindowMode::Windowed));

    for world in [unknown, gone] {
        assert_eq!(check(&world, &set_video_mode(mode(2560, 1440, 144_000))), Ok(()));
        assert_eq!(
            check(&world, &set_video_mode(mode(1280, 720, 60_000))),
            Err(WindowError::UnsupportedVideoMode(mode(1280, 720, 60_000)))
        );
    }
}

#[test]
fn without_a_primary_monitor_the_first_listed_stands_in() {
    let list = vec![
        monitor("HDMI-1", false, vec![mode(1280, 720, 60_000)]),
        monitor("DP-1", false, vec![mode(1920, 1080, 60_000)]),
    ];
    let world = world(Some(list), WindowState::default());

    assert_eq!(check(&world, &set_video_mode(mode(1280, 720, 60_000))), Ok(()));
    assert_eq!(
        check(&world, &set_video_mode(mode(1920, 1080, 60_000))),
        Err(WindowError::UnsupportedVideoMode(mode(1920, 1080, 60_000)))
    );
}

#[test]
fn a_monitor_that_lists_no_video_modes_has_no_exclusive_fullscreen() {
    let world = world(Some(compositor_owned()), on("DP-1", WindowMode::Borderless));

    assert_eq!(
        check(&world, &set_fullscreen(WindowMode::Exclusive)),
        Err(WindowError::UnsupportedExclusiveFullscreen)
    );
    assert_eq!(
        check(&world, &set_video_mode(mode(1920, 1080, 60_000))),
        Err(WindowError::UnsupportedExclusiveFullscreen)
    );
    assert_eq!(check(&world, &set_fullscreen(WindowMode::Windowed)), Ok(()));
    assert_eq!(check(&world, &set_fullscreen(WindowMode::Borderless)), Ok(()));
}

#[test]
fn exclusive_fullscreen_is_there_where_the_windows_monitor_lists_modes() {
    let world = world(Some(desk()), on("HDMI-1", WindowMode::Windowed));

    assert_eq!(check(&world, &set_fullscreen(WindowMode::Exclusive)), Ok(()));
}

#[test]
fn a_request_of_another_kind_asks_nothing_of_the_monitors() {
    let world = world(Some(Vec::new()), WindowState::default());

    assert_eq!(
        check(
            &world,
            &WindowCommand::SetMaximized {
                id: ID,
                maximized: true
            }
        ),
        Ok(())
    );
}

#[test]
fn a_request_is_recorded_for_the_rest_of_the_frame() {
    let mut state = WindowState::default();

    record_monitor_command(&mut state, &set_monitor("HDMI-1"));
    assert_eq!(state.monitor.as_deref(), Some("HDMI-1"));
    assert_eq!(state.fullscreen, WindowMode::Windowed);

    record_monitor_command(&mut state, &set_video_mode(mode(1280, 720, 60_000)));
    assert_eq!(state.fullscreen, WindowMode::Exclusive);
    assert_eq!(state.video_mode, Some(mode(1280, 720, 60_000)));

    record_monitor_command(&mut state, &set_fullscreen(WindowMode::Exclusive));
    assert_eq!(state.video_mode, Some(mode(1280, 720, 60_000)));

    record_monitor_command(&mut state, &set_fullscreen(WindowMode::Borderless));
    assert_eq!(state.fullscreen, WindowMode::Borderless);
    assert_eq!(state.video_mode, None);
    assert_eq!(state.monitor.as_deref(), Some("HDMI-1"));

    record_monitor_command(&mut state, &set_video_mode(mode(1280, 720, 60_000)));
    record_monitor_command(&mut state, &set_fullscreen(WindowMode::Windowed));
    assert_eq!(state.fullscreen, WindowMode::Windowed);
    assert_eq!(state.video_mode, None);
}

#[test]
fn a_chosen_monitor_is_the_one_a_video_mode_in_the_same_frame_is_judged_on() {
    let mut world = world(Some(desk()), on("DP-1", WindowMode::Windowed));

    write_window(&mut world, set_monitor("HDMI-1")).unwrap();
    write_window(&mut world, set_video_mode(mode(1280, 720, 60_000))).unwrap();

    let state = world.resource::<WindowState>().clone();
    assert_eq!(state.monitor.as_deref(), Some("HDMI-1"));
    assert_eq!(state.fullscreen, WindowMode::Exclusive);
    assert_eq!(state.video_mode, Some(mode(1280, 720, 60_000)));
    assert_eq!(world.resource::<Windows>().primary(), Some(&state));
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [set_monitor("HDMI-1"), set_video_mode(mode(1280, 720, 60_000))]
    );
}

#[test]
fn a_refused_request_changes_neither_the_window_nor_the_queue() {
    let mut world = world(Some(desk()), on("DP-1", WindowMode::Windowed));

    assert_eq!(
        write_window(&mut world, set_monitor("HDMI-2")),
        Err(WindowError::UnknownMonitor("HDMI-2".to_string()))
    );
    assert_eq!(
        write_window(&mut world, set_video_mode(mode(1280, 720, 60_000))),
        Err(WindowError::UnsupportedVideoMode(mode(1280, 720, 60_000)))
    );
    assert_eq!(
        write_window(&mut world, set_video_mode(mode(0, 720, 60_000))),
        Err(WindowError::EmptySize)
    );

    assert_eq!(*world.resource::<WindowState>(), on("DP-1", WindowMode::Windowed));
    assert!(world.resource::<WindowCommands>().queue.is_empty());
}

#[test]
fn a_saved_choice_applied_before_a_backend_reports_is_queued_for_it() {
    let mut world = world(None, WindowState::default());

    write_window(&mut world, set_monitor("DP-2")).unwrap();
    write_window(&mut world, set_video_mode(mode(3840, 2160, 120_000))).unwrap();

    let state = world.resource::<WindowState>().clone();
    assert_eq!(state.monitor.as_deref(), Some("DP-2"));
    assert_eq!(state.video_mode, Some(mode(3840, 2160, 120_000)));
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [set_monitor("DP-2"), set_video_mode(mode(3840, 2160, 120_000))]
    );
}
