use acacia_app::{App, PlayerSettings};
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowState, WindowTheme, Windows};

#[test]
fn the_launcher_opens_maximized() {
    let mut window = WindowCommands::default();
    super::open_window(&mut window);
    assert_eq!(
        window.queue,
        [
            WindowCommand::SetTheme {
                id: PRIMARY_WINDOW_ID,
                theme: WindowTheme::Dark,
            },
            WindowCommand::SetTitle {
                id: PRIMARY_WINDOW_ID,
                title: "Acacia Launcher".into(),
            },
            WindowCommand::SetMaximized {
                id: PRIMARY_WINDOW_ID,
                maximized: true,
            },
        ]
    );
}

/// The launcher's sizes held in an app whose main window opened at the
/// launcher project's default size in physical pixels.
fn app_with_main_window(scale_factor: f64, maximized: bool) -> App {
    let mut app = App::new();
    app.add_resource(PlayerSettings {
        default_width: 1120,
        default_height: 720,
        ..PlayerSettings::default()
    });
    app.add_resource(Windows::from_primary(WindowState {
        width: 1120,
        height: 720,
        scale_factor,
        maximized,
        ..WindowState::default()
    }));
    app.add_resource(WindowCommands::default());
    super::keep_window_sizes(&mut app);
    app
}

/// A frame after the platform reported `change` of the main window.
fn frame(app: &mut App, change: impl FnOnce(&mut WindowState)) {
    change(app.world.resource_mut::<Windows>().primary_mut().unwrap());
    app.update();
}

fn min_size(size: [u32; 2]) -> WindowCommand {
    WindowCommand::SetMinSize {
        id: PRIMARY_WINDOW_ID,
        size: Some(size),
    }
}

fn set_size([width, height]: [u32; 2]) -> WindowCommand {
    WindowCommand::SetSize {
        id: PRIMARY_WINDOW_ID,
        width,
        height,
    }
}

#[test]
fn the_launcher_keeps_room_for_both_panes_and_opens_at_its_default_size() {
    let mut app = app_with_main_window(2.0, true);

    frame(&mut app, |_| {});
    frame(&mut app, |window| window.scale_factor = 1.25);
    frame(&mut app, |window| window.maximized = false);

    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        [min_size([1920, 1200]), min_size([1200, 750]), set_size([1400, 900])]
    );
}

/// X11: the window manager answers the maximize some frames after the
/// launcher asked, and ignores the size asked for meanwhile.
#[test]
fn the_launcher_maximized_late_opens_at_its_default_size_when_first_restored() {
    let mut app = app_with_main_window(2.0, false);
    let report = |app: &mut App, maximized, size: [u32; 2]| {
        frame(app, |window| {
            window.maximized = maximized;
            [window.width, window.height] = size;
        });
    };

    frame(&mut app, |_| {});
    frame(&mut app, |_| {});
    report(&mut app, true, [3840, 2100]);
    // The size it was created at, raised to its minimum.
    report(&mut app, false, [1920, 1200]);
    report(&mut app, false, [2240, 1440]);
    report(&mut app, true, [3840, 2100]);
    report(&mut app, false, [1920, 1200]);

    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        [min_size([1920, 1200]), set_size([2240, 1440]), set_size([2240, 1440])]
    );
}

#[cfg(unix)]
#[test]
fn second_launcher_requests_exit_and_focuses_the_first() {
    use acacia_app::{AppExit, FrameDemand};
    use acacia_launcher::instance::LauncherInstancePaths;
    use acacia_launcher::store::LauncherStore;

    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("home"));
    let paths = LauncherInstancePaths::in_dirs(store.paths(), &temp.path().join("runtime"));

    let mut first = App::new();
    first.add_resource(FrameDemand::default());
    first.add_resource(AppExit::default());
    first.add_resource(WindowCommands::default());
    assert!(super::claim_instance(&mut first, &paths, &store).unwrap());
    assert!(!first.world.resource::<AppExit>().is_requested());

    let mut second = App::new();
    second.add_resource(FrameDemand::default());
    second.add_resource(AppExit::default());
    second.add_resource(WindowCommands::default());
    assert!(!super::claim_instance(&mut second, &paths, &store).unwrap());
    assert!(second.world.resource::<AppExit>().is_requested());

    first.update();
    assert!(
        first
            .world
            .resource::<WindowCommands>()
            .queue
            .contains(&WindowCommand::Focus { id: PRIMARY_WINDOW_ID })
    );
}
