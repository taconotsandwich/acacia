use super::*;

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
