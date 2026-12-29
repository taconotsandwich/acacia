use super::*;
use crate::{PRIMARY_WINDOW_ID, WindowCommand, WindowDescriptor};
use acacia_ecs::{IntoSystem, Res, ResMut, System};

fn world_with_main_window(state: WindowState) -> World {
    let mut world = World::new();
    world.insert_resource(Windows::from_primary(state));
    world.insert_resource(WindowCommands::default());
    world
}

fn min_size(id: WindowId, size: [u32; 2]) -> WindowCommand {
    WindowCommand::SetMinSize { id, size: Some(size) }
}

fn only_min(min: [u32; 2]) -> LogicalSizes {
    LogicalSizes {
        min,
        max: None,
        opening: None,
    }
}

#[test]
fn a_logical_size_rounds_to_the_nearest_physical_pixel() {
    assert_eq!(physical_size([520, 620], 1.0), [520, 620]);
    assert_eq!(physical_size([333, 1], 1.5), [500, 2]);
    assert_eq!(physical_size([1100, 720], 1.25), [1375, 900]);
}

#[test]
fn the_primary_window_opens_at_its_projects_default_size() {
    let mut world = World::new();
    assert_eq!(LogicalSizes::of_primary(&world, [1100, 720]), only_min([1100, 720]));

    world.insert_resource(PlayerSettings {
        default_width: 1280,
        default_height: 800,
        ..PlayerSettings::default()
    });
    assert_eq!(
        LogicalSizes::of_primary(&world, [1100, 720]),
        LogicalSizes {
            min: [1100, 720],
            max: None,
            opening: Some([1280, 800]),
        }
    );
}

#[test]
fn a_windows_minimum_size_follows_its_own_scale_factor() {
    let mut world = world_with_main_window(WindowState {
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let panel = world.resource_mut::<Windows>().create(&WindowDescriptor::default());
    track_logical_sizes(&mut world, PRIMARY_WINDOW_ID, only_min([1100, 720]));
    track_logical_sizes(&mut world, panel, only_min([320, 240]));

    keep_logical_sizes(&mut world);
    keep_logical_sizes(&mut world);
    // The panel is dragged to a monitor with another scale; the main window
    // stays where it is.
    world.resource_mut::<Windows>().get_mut(panel).unwrap().scale_factor = 1.5;
    keep_logical_sizes(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [
            min_size(PRIMARY_WINDOW_ID, [2200, 1440]),
            min_size(panel, [320, 240]),
            min_size(panel, [480, 360]),
        ]
    );
}

#[test]
fn an_opening_size_is_asked_for_once_when_the_window_is_first_restored() {
    let mut world = world_with_main_window(WindowState {
        width: 1120,
        height: 720,
        scale_factor: 2.0,
        maximized: true,
        ..WindowState::default()
    });
    let sizes = LogicalSizes {
        min: [960, 600],
        max: None,
        opening: Some([1120, 720]),
    };
    track_logical_sizes(&mut world, PRIMARY_WINDOW_ID, sizes);
    let main = |world: &mut World, change: fn(&mut WindowState)| {
        change(world.resource_mut::<Windows>().primary_mut().unwrap());
        keep_logical_sizes(world);
    };

    keep_logical_sizes(&mut world);
    main(&mut world, |window| {
        window.maximized = false;
        window.minimized = true;
    });
    main(&mut world, |window| {
        window.minimized = false;
        window.fullscreen = WindowMode::Borderless;
    });
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min_size(PRIMARY_WINDOW_ID, [1920, 1200])]
    );

    main(&mut world, |window| {
        window.fullscreen = WindowMode::Windowed;
        window.scale_factor = 1.5;
    });
    main(&mut world, |window| window.scale_factor = 1.0);

    assert_eq!(
        world.resource::<WindowCommands>().queue[1..],
        [
            min_size(PRIMARY_WINDOW_ID, [1440, 900]),
            WindowCommand::SetSize {
                id: PRIMARY_WINDOW_ID,
                width: 1680,
                height: 1080,
            },
            min_size(PRIMARY_WINDOW_ID, [960, 600]),
        ]
    );
}

#[test]
fn an_opening_size_is_asked_for_only_by_a_smaller_window() {
    let asked_by = |[width, height]: [u32; 2]| {
        let mut world = world_with_main_window(WindowState {
            width,
            height,
            scale_factor: 1.5,
            ..WindowState::default()
        });
        let sizes = LogicalSizes {
            min: [960, 600],
            max: None,
            opening: Some([1120, 720]),
        };
        track_logical_sizes(&mut world, PRIMARY_WINDOW_ID, sizes);
        keep_logical_sizes(&mut world);
        // What the user makes of the window later is not undone.
        let mut windows = world.resource_mut::<Windows>();
        let window = windows.primary_mut().unwrap();
        [window.width, window.height] = [1440, 900];
        keep_logical_sizes(&mut world);
        world.resource::<WindowCommands>().queue[1..].to_vec()
    };
    let ask = [WindowCommand::SetSize {
        id: PRIMARY_WINDOW_ID,
        width: 1680,
        height: 1080,
    }];
    let nothing: [WindowCommand; 0] = [];

    assert_eq!(asked_by([1120, 720]), ask);
    assert_eq!(asked_by([1680, 900]), ask);
    assert_eq!(asked_by([1440, 1080]), ask);
    assert_eq!(asked_by([1680, 1080]), nothing);
    // Half the screen, on the left and at the top.
    assert_eq!(asked_by([1440, 1600]), nothing);
    assert_eq!(asked_by([2880, 900]), nothing);
}

/// A tool's main window created at `opening` in physical pixels, on a monitor
/// at scale 2, before the platform says anything of it.
fn world_with_created_window(min: [u32; 2], opening: [u32; 2]) -> World {
    let mut world = world_with_main_window(WindowState {
        width: opening[0],
        height: opening[1],
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let sizes = LogicalSizes {
        min,
        max: None,
        opening: Some(opening),
    };
    track_logical_sizes(&mut world, PRIMARY_WINDOW_ID, sizes);
    world
}

/// A frame after the platform reported the main window at `size`.
fn report(world: &mut World, maximized: bool, size: [u32; 2]) {
    let resize = |window: &mut WindowState| {
        [window.width, window.height] = size;
        window.maximized = maximized;
    };
    resize(world.resource_mut::<Windows>().primary_mut().unwrap());
    keep_logical_sizes(world);
}

/// Every size the main window was asked to take so far.
fn asked_sizes(world: &World) -> Vec<[u32; 2]> {
    let commands = world.resource::<WindowCommands>();
    let sizes = commands.queue.iter().filter_map(|command| match command {
        WindowCommand::SetSize { width, height, .. } => Some([*width, *height]),
        _ => None,
    });
    sizes.collect()
}

const SCREEN: [u32; 2] = [3840, 2100];

/// X11: maximizing is a request to the window manager, and the state says no
/// until the window manager answers with a resize.
#[test]
fn a_window_maximized_late_takes_its_opening_size_when_first_restored() {
    // The editor's sizes and the launcher's.
    for (min, opening) in [([1100, 720], [1100, 720]), ([960, 600], [1120, 720])] {
        let physical = opening.map(|side| side * 2);
        let mut world = world_with_created_window(min, opening);

        for _ in 0..3 {
            keep_logical_sizes(&mut world);
        }
        // The answer comes, and the size asked for meanwhile was ignored.
        report(&mut world, true, SCREEN);
        report(&mut world, true, SCREEN);
        assert_eq!(asked_sizes(&world), [physical]);

        report(&mut world, false, opening);
        report(&mut world, false, opening);
        assert_eq!(asked_sizes(&world), [physical, physical]);

        report(&mut world, false, physical);
        report(&mut world, true, SCREEN);
        report(&mut world, false, opening);
        assert_eq!(asked_sizes(&world), [physical, physical], "it had its opening size");
    }
}

#[test]
fn a_window_the_platform_never_maximizes_takes_its_opening_size_at_once() {
    let mut world = world_with_created_window([960, 600], [1120, 720]);

    keep_logical_sizes(&mut world);
    assert_eq!(asked_sizes(&world), [[2240, 1440]]);

    report(&mut world, false, [2240, 1440]);
    report(&mut world, false, [2000, 1300]);
    report(&mut world, true, SCREEN);
    report(&mut world, false, [2000, 1300]);
    assert_eq!(asked_sizes(&world), [[2240, 1440]], "it had its opening size");
}

#[test]
fn a_window_whose_size_request_is_ignored_is_asked_once_until_the_user_resizes_it() {
    let mut world = world_with_created_window([960, 600], [1120, 720]);

    for _ in 0..5 {
        keep_logical_sizes(&mut world);
    }
    assert_eq!(asked_sizes(&world), [[2240, 1440]]);

    report(&mut world, false, [2000, 1300]);
    report(&mut world, true, SCREEN);
    report(&mut world, false, [2000, 1300]);
    assert_eq!(asked_sizes(&world), [[2240, 1440]], "the user chose another size");
}

#[test]
fn an_opening_size_still_owed_is_asked_for_at_the_scale_the_window_moves_to() {
    let mut world = world_with_created_window([960, 600], [1120, 720]);
    keep_logical_sizes(&mut world);

    // The platform keeps the window's logical size on the other monitor.
    world.resource_mut::<Windows>().primary_mut().unwrap().scale_factor = 1.5;
    report(&mut world, false, [840, 540]);

    assert_eq!(asked_sizes(&world), [[2240, 1440], [1680, 1080]]);
}

/// Whether the kept sizes and the window commands were written since a system
/// last read them.
struct Written([bool; 2]);
impl Resource for Written {}

fn read_written(sizes: Res<'_, WindowSizes>, commands: Res<'_, WindowCommands>, mut written: ResMut<'_, Written>) {
    written.0 = [sizes.is_changed(), commands.is_changed()];
}

#[test]
fn a_frame_with_nothing_to_ask_writes_no_resource() {
    let mut world = world_with_created_window([960, 600], [1120, 720]);
    world.insert_resource(Written([false; 2]));
    let mut reader = read_written.into_system();
    reader.initialize(&mut world);
    let mut written = |world: &mut World| {
        reader.run(world);
        world.resource::<Written>().0
    };

    keep_logical_sizes(&mut world);
    assert_eq!(written(&mut world), [true, true], "the first frame asks for both sizes");
    keep_logical_sizes(&mut world);
    assert_eq!(
        written(&mut world),
        [false, false],
        "it is asked, and still owed its size"
    );

    report(&mut world, true, SCREEN);
    assert_eq!(written(&mut world), [true, false], "the next restore asks again");
    keep_logical_sizes(&mut world);
    assert_eq!(written(&mut world), [false, false], "it stays maximized");

    report(&mut world, false, [2240, 1440]);
    assert_eq!(written(&mut world), [true, false], "it has its opening size");
    report(&mut world, false, [2000, 1300]);
    assert_eq!(written(&mut world), [false, false], "nothing is owed any more");
}

#[test]
fn a_window_that_is_gone_is_forgotten() {
    let mut world = world_with_main_window(WindowState::default());
    let panel = world.resource_mut::<Windows>().create(&WindowDescriptor::default());
    track_logical_sizes(&mut world, panel, only_min([320, 240]));
    keep_logical_sizes(&mut world);

    world.resource_mut::<Windows>().remove(panel);
    keep_logical_sizes(&mut world);
    // Another window that takes the id is not held to the sizes of the first.
    let mut reused = WindowState::from_descriptor_for(panel, &WindowDescriptor::default());
    reused.scale_factor = 2.0;
    world.resource_mut::<Windows>().insert(reused);
    keep_logical_sizes(&mut world);

    assert_eq!(world.resource::<WindowCommands>().queue, [min_size(panel, [320, 240])]);
}

#[test]
fn tracked_sizes_wait_for_the_window_states() {
    let mut world = World::new();
    keep_logical_sizes(&mut world);
    track_logical_sizes(&mut world, PRIMARY_WINDOW_ID, only_min([1100, 720]));
    keep_logical_sizes(&mut world);

    world.insert_resource(Windows::from_primary(WindowState::default()));
    world.insert_resource(WindowCommands::default());
    keep_logical_sizes(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min_size(PRIMARY_WINDOW_ID, [1100, 720])]
    );
}

#[test]
fn a_windows_maximum_size_follows_scale_updates_and_clears() {
    let mut world = world_with_main_window(WindowState {
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let panel = world.resource_mut::<Windows>().create(&WindowDescriptor::default());
    world.resource_mut::<Windows>().get_mut(panel).unwrap().scale_factor = 2.0;
    track_logical_sizes(
        &mut world,
        panel,
        LogicalSizes {
            min: [240, 120],
            max: Some([640, 480]),
            opening: None,
        },
    );

    keep_logical_sizes(&mut world);
    keep_logical_sizes(&mut world);
    world.resource_mut::<Windows>().get_mut(panel).unwrap().scale_factor = 1.5;
    keep_logical_sizes(&mut world);
    track_logical_sizes(
        &mut world,
        panel,
        LogicalSizes {
            min: [240, 120],
            max: Some([800, 600]),
            opening: None,
        },
    );
    keep_logical_sizes(&mut world);
    track_logical_sizes(
        &mut world,
        panel,
        LogicalSizes {
            min: [240, 120],
            max: None,
            opening: None,
        },
    );
    keep_logical_sizes(&mut world);
    keep_logical_sizes(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [
            min_size(panel, [480, 240]),
            WindowCommand::SetMaxSize {
                id: panel,
                size: Some([1280, 960]),
            },
            min_size(panel, [360, 180]),
            WindowCommand::SetMaxSize {
                id: panel,
                size: Some([960, 720]),
            },
            WindowCommand::SetMaxSize {
                id: panel,
                size: Some([1200, 900]),
            },
            WindowCommand::SetMaxSize { id: panel, size: None },
        ]
    );
}
