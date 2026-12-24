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
fn the_main_window_takes_the_editors_minimum_and_its_projects_default_size() {
    let mut world = World::new();
    assert_eq!(
        main_window_sizes(&world),
        LogicalSizes {
            min: [1100, 720],
            opening: None,
        }
    );

    world.insert_resource(PlayerSettings {
        default_width: 1280,
        default_height: 800,
        ..PlayerSettings::default()
    });
    assert_eq!(
        main_window_sizes(&world),
        LogicalSizes {
            min: [1100, 720],
            opening: Some([1280, 800]),
        }
    );
}
