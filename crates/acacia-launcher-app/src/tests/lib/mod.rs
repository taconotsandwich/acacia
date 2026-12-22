use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowTheme};

#[test]
fn the_launcher_opens_maximized_with_room_for_both_panes() {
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
            WindowCommand::SetMinSize {
                id: PRIMARY_WINDOW_ID,
                size: Some([960, 600]),
            },
            WindowCommand::SetMaximized {
                id: PRIMARY_WINDOW_ID,
                maximized: true,
            },
        ]
    );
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
