use super::*;

#[test]
fn project_relative_path_rebases_paths_inside_the_project() {
    let root = PathBuf::from("/projects/samples/sample-3d-minimal");
    let picked = root.join("assets/x.wav");
    assert_eq!(
        project_relative_path(&root, &picked),
        Some("assets/x.wav".to_string())
    );
}

#[test]
fn project_relative_path_rejects_paths_outside_the_project() {
    let root = PathBuf::from("/projects/samples/sample-3d-minimal");
    let picked = Path::new("/elsewhere/x.wav");
    assert_eq!(project_relative_path(&root, picked), None);
}

#[test]
fn project_relative_path_joins_nested_subdirectories() {
    let root = PathBuf::from("/projects/samples/sample-3d-minimal");
    let picked = root.join("assets/audio/sfx/jump.wav");
    assert_eq!(
        project_relative_path(&root, &picked),
        Some("assets/audio/sfx/jump.wav".to_string())
    );
}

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

#[test]
fn array_path_strips_only_a_trailing_index_suffix() {
    // Element rows arrive as "field[i]"; the bare array path drops the suffix.
    assert_eq!(array_path_from_field_key("waypoints[2]"), "waypoints");
    // Header rows already carry the bare name and pass through untouched.
    assert_eq!(array_path_from_field_key("waypoints"), "waypoints");
    // Only the trailing index is removed, so nested paths keep their indices.
    assert_eq!(
        array_path_from_field_key("path[0].points[3]"),
        "path[0].points"
    );
    assert_eq!(
        array_path_from_field_key("dictionary_targets[2].Value"),
        "dictionary_targets"
    );
    assert_eq!(
        array_path_from_field_key("aggregate_targets[1].Holder.Target"),
        "aggregate_targets"
    );
}

#[test]
fn array_op_maps_insert_and_remove() {
    assert_eq!(
        component_array_op_from("insert", -1),
        Some(ComponentArrayOp::Insert)
    );
    // Insert ignores the index entirely (it always appends).
    assert_eq!(
        component_array_op_from("insert", 5),
        Some(ComponentArrayOp::Insert)
    );
    assert_eq!(
        component_array_op_from("remove", 2),
        Some(ComponentArrayOp::Remove(2))
    );
}

#[test]
fn array_op_maps_moves_and_guards_top_of_list() {
    assert_eq!(
        component_array_op_from("move-up", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 1 })
    );
    assert_eq!(
        component_array_op_from("move-down", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 3 })
    );
    // Move-up at the top of the list is a no-op (the session guards the
    // bottom; the row count is not available to guard it in the wire).
    assert_eq!(component_array_op_from("move-up", 0), None);
}

#[test]
fn array_op_rejects_unknown_op_and_negative_positional_index() {
    assert_eq!(component_array_op_from("shuffle", 0), None);
    assert_eq!(component_array_op_from("remove", -1), None);
    assert_eq!(component_array_op_from("move-down", -1), None);
}

/// The "open recent" handler short-circuits to "already open" when the picked
/// entry resolves to the current project. The comparison canonicalizes both
/// sides so a recents entry (stored canonical) matches a loaded root reported
/// via a non-canonical (e.g. `.`-suffixed) path, and a different directory or
/// a missing path is reported as not-current.
#[test]
fn project_path_matches_current_canonicalizes_and_distinguishes() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project = temp.path().join("project");
    let other = temp.path().join("other");
    std::fs::create_dir(&project).expect("create project dir");
    std::fs::create_dir(&other).expect("create other dir");

    // Same directory addressed two ways canonicalizes to a match.
    assert!(project_path_matches_current(&project.join("."), &project));
    // A different existing directory is not the current project.
    assert!(!project_path_matches_current(&other, &project));
    // A missing candidate falls back to a plain comparison: equal raw paths
    // still match, an unequal one does not.
    let missing = temp.path().join("missing");
    assert!(project_path_matches_current(&missing, &missing));
    assert!(!project_path_matches_current(&missing, &project));
}
