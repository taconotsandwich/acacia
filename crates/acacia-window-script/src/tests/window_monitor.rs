use acacia_app::WindowMode;
use acacia_core::{Vector2Int, WindowId};
use acacia_ecs::World;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::engine::report_monitors;
use acacia_window::{
    MonitorInfo, Monitors, PointerCapabilities, VideoMode, WindowCommand, WindowCommands, WindowError, WindowState,
    Windows,
};

use crate::Window;

fn mode(width: u32, height: u32, refresh_rate_millihertz: u32) -> VideoMode {
    VideoMode {
        width,
        height,
        refresh_rate_millihertz,
    }
}

fn monitor(name: &str, position: Option<Vector2Int>, video_modes: Vec<VideoMode>) -> MonitorInfo {
    let mut monitor = MonitorInfo::default();
    monitor.name = name.to_string();
    monitor.position = position;
    [monitor.width, monitor.height] = [1920, 1080];
    monitor.refresh_rate_millihertz = Some(60_000);
    monitor.is_primary = name == "DP-1";
    monitor.video_modes = video_modes;
    monitor
}

/// The monitors as a backend reported them.
fn reported(list: Vec<MonitorInfo>) -> Monitors {
    let mut world = World::new();
    report_monitors(&mut world, list);
    world.remove_resource::<Monitors>().unwrap()
}

fn desk() -> Monitors {
    reported(vec![
        monitor("DP-1", Some(Vector2Int::new(0, 0)), vec![mode(1920, 1080, 60_000)]),
        monitor(
            "HDMI-1",
            Some(Vector2Int::new(1920, 0)),
            vec![mode(1280, 720, 60_000), mode(1920, 1080, 120_000)],
        ),
    ])
}

fn harness(monitors: Option<Monitors>, state: WindowState) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(Windows::from_primary(state.clone()));
    harness.insert_resource(state);
    harness.insert_resource(WindowCommands::default());
    harness.insert_resource(PointerCapabilities::default());
    if let Some(monitors) = monitors {
        harness.insert_resource(monitors);
    }
    let node = harness.spawn();
    (harness, node)
}

fn queued(ctx: &acacia_script_host::ctx::ScriptCtx<'_>) -> Vec<WindowCommand> {
    ctx.resource::<WindowCommands>().unwrap().queue.clone()
}

#[test]
fn a_window_reads_the_monitor_and_video_mode_the_platform_reported() {
    let state = WindowState {
        monitor: Some("HDMI-1".to_string()),
        fullscreen: WindowMode::Exclusive,
        video_mode: Some(mode(1920, 1080, 120_000)),
        ..WindowState::default()
    };
    let (mut harness, node) = harness(Some(desk()), state);
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.monitor(ctx).as_deref(), Some("HDMI-1"));
        assert_eq!(main.video_mode(ctx), Some(mode(1920, 1080, 120_000)));
        assert_eq!(main.mode(ctx), Some(WindowMode::Exclusive));
        assert_eq!(Window::try_get(ctx, acacia_core::engine::window_id_from_raw(7)), None);
    });
}

#[test]
fn a_window_the_platform_says_nothing_of_has_no_monitor_and_no_video_mode() {
    let (mut harness, node) = harness(Some(desk()), WindowState::default());
    harness.ctx(node, |ctx| {
        assert_eq!(Window::main().monitor(ctx), None);
        assert_eq!(Window::main().video_mode(ctx), None);
    });
}

#[test]
fn choosing_a_monitor_and_a_video_mode_shows_at_once_and_queues_for_the_platform() {
    let (mut harness, node) = harness(Some(desk()), WindowState::default());
    harness.ctx(node, |ctx| {
        let main = Window::main();

        main.set_monitor(ctx, "HDMI-1").unwrap();
        main.set_video_mode(ctx, mode(1280, 720, 60_000)).unwrap();

        assert_eq!(main.monitor(ctx).as_deref(), Some("HDMI-1"));
        assert_eq!(main.video_mode(ctx), Some(mode(1280, 720, 60_000)));
        assert_eq!(main.mode(ctx), Some(WindowMode::Exclusive));
        let state = ctx.resource::<WindowState>().unwrap().clone();
        assert_eq!(ctx.resource::<Windows>().unwrap().primary(), Some(&state));
        let id = WindowId::PRIMARY;
        assert_eq!(
            queued(ctx),
            [
                WindowCommand::SetMonitor {
                    id,
                    name: "HDMI-1".to_string()
                },
                WindowCommand::SetVideoMode {
                    id,
                    mode: mode(1280, 720, 60_000)
                },
            ]
        );

        main.set_mode(ctx, WindowMode::Borderless).unwrap();
        assert_eq!(main.video_mode(ctx), None);
        assert_eq!(main.monitor(ctx).as_deref(), Some("HDMI-1"));
    });
}

#[test]
fn what_the_monitors_do_not_list_is_refused_and_changes_nothing() {
    let (mut harness, node) = harness(Some(desk()), WindowState::default());
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(
            main.set_monitor(ctx, "DP-3"),
            Err(WindowError::UnknownMonitor("DP-3".to_string()))
        );
        assert_eq!(
            main.set_video_mode(ctx, mode(1280, 720, 60_000)),
            Err(WindowError::UnsupportedVideoMode(mode(1280, 720, 60_000)))
        );
        assert_eq!(
            main.set_video_mode(ctx, mode(0, 0, 60_000)),
            Err(WindowError::EmptySize)
        );

        assert_eq!(main.monitor(ctx), None);
        assert_eq!(main.video_mode(ctx), None);
        assert_eq!(main.mode(ctx), Some(WindowMode::Windowed));
        assert!(queued(ctx).is_empty());
    });
}

#[test]
fn a_platform_that_keeps_its_monitors_to_itself_refuses_what_it_cannot_do() {
    let compositor_owned = reported(vec![monitor("DP-1", None, Vec::new())]);
    let (mut harness, node) = harness(Some(compositor_owned), WindowState::default());
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(
            main.set_monitor(ctx, "DP-1"),
            Err(WindowError::UnknownMonitorPosition("DP-1".to_string()))
        );
        assert_eq!(
            main.set_mode(ctx, WindowMode::Exclusive),
            Err(WindowError::UnsupportedExclusiveFullscreen)
        );
        assert_eq!(
            main.set_video_mode(ctx, mode(1920, 1080, 60_000)),
            Err(WindowError::UnsupportedExclusiveFullscreen)
        );
        assert!(queued(ctx).is_empty());

        main.set_mode(ctx, WindowMode::Borderless).unwrap();
        main.set_monitor(ctx, "DP-1").unwrap();
        assert_eq!(main.monitor(ctx).as_deref(), Some("DP-1"));
    });
}

#[test]
fn a_saved_choice_applied_before_the_backend_reports_is_kept_for_it() {
    for monitors in [None, Some(Monitors::default())] {
        let (mut harness, node) = harness(monitors, WindowState::default());
        harness.ctx(node, |ctx| {
            let main = Window::main();

            main.set_monitor(ctx, "DP-2").unwrap();
            main.set_video_mode(ctx, mode(3840, 2160, 120_000)).unwrap();

            let id = WindowId::PRIMARY;
            assert_eq!(
                queued(ctx),
                [
                    WindowCommand::SetMonitor {
                        id,
                        name: "DP-2".to_string()
                    },
                    WindowCommand::SetVideoMode {
                        id,
                        mode: mode(3840, 2160, 120_000)
                    },
                ]
            );
        });
    }
}

#[test]
fn a_closed_window_has_no_monitor_and_refuses_one() {
    let (mut harness, node) = harness(Some(desk()), WindowState::default());
    harness.ctx(node, |ctx| {
        let gone = Window::create(ctx, &acacia_window::WindowDescriptor::default()).unwrap();
        ctx.resource_mut::<Windows>().unwrap().remove(gone.id());

        assert_eq!(gone.monitor(ctx), None);
        assert_eq!(gone.video_mode(ctx), None);
        assert_eq!(
            gone.set_monitor(ctx, "DP-1"),
            Err(WindowError::UnknownWindow(gone.id()))
        );
    });
}
