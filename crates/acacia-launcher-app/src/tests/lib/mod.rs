use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowTheme};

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

#[test]
fn the_launcher_keeps_room_for_both_panes_at_its_windows_scale() {
    use acacia_ecs::World;
    use acacia_window::WindowState;

    let mut world = World::new();
    world.insert_resource(super::WindowSizes::default());
    world.insert_resource(WindowState {
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(WindowCommands::default());

    super::keep_window_sizes(&mut world);
    super::keep_window_sizes(&mut world);
    world.resource_mut::<WindowState>().scale_factor = 1.25;
    super::keep_window_sizes(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min_size([1920, 1200]), min_size([1200, 750])]
    );
}

#[test]
fn the_launcher_takes_its_default_size_at_its_windows_scale_when_first_restored() {
    use acacia_app::{PlayerSettings, WindowMode};
    use acacia_ecs::World;
    use acacia_window::WindowState;

    let mut world = World::new();
    world.insert_resource(super::WindowSizes::default());
    world.insert_resource(PlayerSettings {
        default_width: 1120,
        default_height: 720,
        ..PlayerSettings::default()
    });
    world.insert_resource(WindowState {
        scale_factor: 2.0,
        maximized: true,
        ..WindowState::default()
    });
    world.insert_resource(WindowCommands::default());
    let window = |world: &mut World, change: fn(&mut WindowState)| {
        change(world.resource_mut::<WindowState>());
        super::keep_window_sizes(world);
    };

    super::keep_window_sizes(&mut world);
    window(&mut world, |window| {
        window.maximized = false;
        window.minimized = true;
    });
    window(&mut world, |window| {
        window.minimized = false;
        window.fullscreen = WindowMode::Borderless;
    });
    assert_eq!(world.resource::<WindowCommands>().queue, [min_size([1920, 1200])]);

    window(&mut world, |window| {
        window.fullscreen = WindowMode::Windowed;
        window.scale_factor = 1.5;
    });
    window(&mut world, |window| window.scale_factor = 1.0);

    assert_eq!(
        world.resource::<WindowCommands>().queue[1..],
        [
            min_size([1440, 900]),
            WindowCommand::SetSize {
                id: PRIMARY_WINDOW_ID,
                width: 1680,
                height: 1080,
            },
            min_size([960, 600]),
        ]
    );
}

fn min_size(size: [u32; 2]) -> WindowCommand {
    WindowCommand::SetMinSize {
        id: PRIMARY_WINDOW_ID,
        size: Some(size),
    }
}

#[cfg(unix)]
#[test]
fn second_launcher_requests_exit_and_focuses_the_first() {
    use acacia_app::{App, AppExit, FrameDemand};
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
