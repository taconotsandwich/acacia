use super::*;
use acacia_app::PlayerSettings;
use acacia_editor::state::EditorState;
use acacia_window::WindowCommand;
use acacia_window::engine::keep_logical_sizes;

#[test]
fn window_title_handles_no_project_no_world_unsaved_world_and_saved_world() {
    let mut state = EditorState::default();
    assert_eq!(window_title(&state.snapshot()), "Acacia");

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    state.set_project("Starship", project_dir.display().to_string(), "");
    assert_eq!(window_title(&state.snapshot()), "Starship");

    // An unsaved new world using the default untitled path displays Untitled.
    state.new_world("assets/worlds/untitled.acacia");
    assert_eq!(window_title(&state.snapshot()), "Starship — Untitled");

    // An unsaved world with an empty path also displays Untitled.
    state.new_world("");
    assert_eq!(window_title(&state.snapshot()), "Starship — Untitled");

    // A saved world displays its file name.
    state.new_world("assets/worlds/levels/bridge.acacia");
    assert_eq!(window_title(&state.snapshot()), "Starship — bridge.acacia");

    // Once untitled.acacia actually exists on disk, it displays its file name.
    let saved_untitled = project_dir.join("assets/worlds/untitled.acacia");
    std::fs::create_dir_all(saved_untitled.parent().unwrap()).unwrap();
    std::fs::write(&saved_untitled, b"").unwrap();
    state.new_world("assets/worlds/untitled.acacia");
    assert_eq!(window_title(&state.snapshot()), "Starship — untitled.acacia");
}

/// X11: the window manager answers the maximize some frames after the editor
/// asked, and ignores the size asked for meanwhile.
#[test]
fn the_editor_maximized_late_opens_at_its_default_size_when_first_restored() {
    let mut world = World::new();
    world.insert_resource(PlayerSettings {
        default_width: 1100,
        default_height: 720,
        ..PlayerSettings::default()
    });
    world.insert_resource(Windows::from_primary(WindowState {
        width: 1100,
        height: 720,
        scale_factor: 2.0,
        ..WindowState::default()
    }));
    world.insert_resource(WindowCommands::default());
    track_main_window(&mut world);
    let report = |world: &mut World, maximized, size: [u32; 2]| {
        let resize = |window: &mut WindowState| {
            window.maximized = maximized;
            [window.width, window.height] = size;
        };
        resize(world.resource_mut::<Windows>().primary_mut().unwrap());
        keep_logical_sizes(world);
    };

    keep_logical_sizes(&mut world);
    keep_logical_sizes(&mut world);
    report(&mut world, true, [3840, 2100]);
    report(&mut world, false, [1100, 720]);
    report(&mut world, false, [2200, 1440]);
    report(&mut world, true, [3840, 2100]);
    report(&mut world, false, [1100, 720]);

    let id = PRIMARY_WINDOW_ID;
    let opening = WindowCommand::SetSize {
        id,
        width: 2200,
        height: 1440,
    };
    let min = WindowCommand::SetMinSize {
        id,
        size: Some([2200, 1440]),
    };
    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min, opening.clone(), opening]
    );
}
