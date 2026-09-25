use acacia_ecs::World;
use acacia_window::{WindowCommand, WindowCommands, WindowDescriptor, WindowState, Windows};

use super::open_floating_window;

fn world_with_main_window(desktop_origin: Option<[i32; 2]>) -> World {
    let mut world = World::new();
    world.insert_resource(Windows::from_primary(WindowState {
        desktop_origin,
        scale_factor: 2.0,
        ..Default::default()
    }));
    world.insert_resource(WindowCommands::default());
    world
}

#[test]
fn a_floating_panel_opens_at_its_own_size_below_and_right_of_the_main_window() {
    let mut world = world_with_main_window(Some([100, 40]));

    let id = open_floating_window(&mut world, "Inspector");

    let state = world.resource::<Windows>().get(id).cloned().unwrap();
    assert_eq!(state.title, "Inspector");
    assert_eq!((state.width, state.height), (520, 620));
    // 72 logical pixels on each axis, at the main window's scale.
    assert_eq!(state.desktop_origin, Some([244, 184]));
    let descriptor = WindowDescriptor {
        title: "Inspector".into(),
        width: 520,
        height: 620,
        decorations: true,
        ..Default::default()
    };
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        vec![
            WindowCommand::Create { id, descriptor },
            WindowCommand::SetMinSize {
                id,
                size: Some([320, 240]),
            },
        ]
    );
}

#[test]
fn without_the_main_window_origin_the_platform_places_a_floating_panel() {
    let mut world = world_with_main_window(None);

    let id = open_floating_window(&mut world, "Graph");

    let windows = world.resource::<Windows>();
    assert_eq!(windows.get(id).unwrap().desktop_origin, None);
}
