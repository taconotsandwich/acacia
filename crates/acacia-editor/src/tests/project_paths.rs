use super::*;
use std::path::{Path, PathBuf};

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

#[cfg(unix)]
#[test]
fn project_relative_path_resolves_dialog_aliases_before_a_file_exists() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let alias = temp.path().join("alias");
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    assert_eq!(
        project_relative_path(&root, &alias.join("assets/new/world.acacia")),
        Some("assets/new/world.acacia".into())
    );
    let outside = temp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("assets/external")).unwrap();
    assert_eq!(
        project_relative_path(&root, &alias.join("assets/external/world.acacia")),
        None
    );
    assert_eq!(
        project_relative_path(&root, &alias.join("assets/missing/../../outside.acacia")),
        None
    );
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
