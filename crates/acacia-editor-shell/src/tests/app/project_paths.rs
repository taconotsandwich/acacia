use super::*;

#[test]
fn world_open_argument_rebases_a_pick_inside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = root.join("assets/worlds/level1.acacia");
    assert_eq!(
        world_open_argument(&root, &picked),
        Ok("assets/worlds/level1.acacia".to_string())
    );
}

#[test]
fn world_open_argument_rejects_a_pick_outside_the_project() {
    let root = PathBuf::from("/projects/world-game");
    let picked = Path::new("/elsewhere/level1.acacia");
    let err = world_open_argument(&root, picked).unwrap_err();
    assert!(err.contains("outside the project"), "message: {err}");
}

#[test]
fn save_world_as_filename_seed_uses_the_document_file_name() {
    assert_eq!(
        save_world_as_filename_seed(Some("assets/worlds/level1.acacia")),
        "level1.acacia"
    );
}

#[test]
fn save_world_as_filename_seed_handles_a_bare_file_name() {
    assert_eq!(
        save_world_as_filename_seed(Some("world.acacia")),
        "world.acacia"
    );
}

#[test]
fn save_world_as_filename_seed_falls_back_when_no_document_is_open() {
    assert_eq!(save_world_as_filename_seed(None), "untitled.acacia");
}

#[test]
fn save_world_as_filename_seed_falls_back_on_a_trailing_separator() {
    // A path that ends in a slash has no file-name segment; the default name
    // keeps the dialog seeded instead of opening with an empty field.
    assert_eq!(
        save_world_as_filename_seed(Some("assets/worlds/")),
        "untitled.acacia"
    );
}
