use super::*;
use acacia_editor::state::EditorState;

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

#[test]
fn the_main_windows_minimum_size_follows_its_scale_factor() {
    use acacia_window::WindowCommand;

    let mut world = World::new();
    world.insert_resource(DocumentChrome::default());
    world.insert_resource(WindowState {
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(WindowCommands::default());
    let min_size = |size| WindowCommand::SetMinSize {
        id: PRIMARY_WINDOW_ID,
        size: Some(size),
    };

    keep_min_size(&mut world);
    keep_min_size(&mut world);
    world.resource_mut::<WindowState>().scale_factor = 1.5;
    keep_min_size(&mut world);

    assert_eq!(
        world.resource::<WindowCommands>().queue,
        [min_size([2200, 1440]), min_size([1650, 1080])]
    );
}
