//! Renames that change only the case of a file name. A file system that
//! folds case finds the file under both names, so the folder's listing says
//! which name the file has.

use super::super::paths::other_file_stands_at;
use super::*;

/// The names under which `folder` lists `name`, in any case.
fn listed(folder: &Path, name: &str) -> Vec<String> {
    std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|listed| listed.eq_ignore_ascii_case(name))
        .collect()
}

/// The editor renames an asset to its own name in another case: the folder
/// lists the new name, the registry holds it, undo names the file as before
/// and redo as renamed.
#[test]
fn a_rename_that_changes_only_case_renames_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let folder = project_dir.join("assets/custom");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("player.txt"), "player").unwrap();
    register_project_asset(&service, &mut state, "assets/custom/player.txt").unwrap();
    let id = read_test_registry(&project_dir)
        .lookup_by_path("assets/custom/player.txt")
        .unwrap()
        .id();

    let operation = rename_project_asset_journaled(&service, &mut state, &id.to_string(), "Player.txt").unwrap();

    assert_eq!(listed(&folder, "player.txt"), ["Player.txt"]);
    assert_eq!(std::fs::read_to_string(folder.join("Player.txt")).unwrap(), "player");
    let registry = read_test_registry(&project_dir);
    assert_eq!(registry.lookup(id).unwrap().path(), "assets/custom/Player.txt");
    assert!(
        state
            .assets()
            .iter()
            .any(|asset| asset.path == "assets/custom/Player.txt")
    );

    operation.undo(&service).unwrap();
    assert_eq!(listed(&folder, "player.txt"), ["player.txt"]);
    assert_eq!(
        read_test_registry(&project_dir).lookup(id).unwrap().path(),
        "assets/custom/player.txt"
    );
    operation.redo(&service).unwrap();
    assert_eq!(listed(&folder, "player.txt"), ["Player.txt"]);
}

/// A name in another case of the file being moved is free, on a file
/// system that folds case as on one that does not.
#[test]
fn the_name_of_the_moved_file_in_another_case_is_free() {
    let temp = tempfile::tempdir().unwrap();
    let from = temp.path().join("player.txt");
    std::fs::write(&from, "player").unwrap();

    assert!(!other_file_stands_at(&from, &temp.path().join("Player.txt")).unwrap());
    assert!(!other_file_stands_at(&from, &temp.path().join("hero.txt")).unwrap());
}

/// Another file at the target is in the way, also when it is a second name
/// of the moved file itself: the folder lists that name.
#[test]
fn a_listed_name_is_taken() {
    let temp = tempfile::tempdir().unwrap();
    let from = temp.path().join("player.txt");
    let other = temp.path().join("enemy.txt");
    let link = temp.path().join("hero.txt");
    std::fs::write(&from, "player").unwrap();
    std::fs::write(&other, "enemy").unwrap();
    std::fs::hard_link(&from, &link).unwrap();

    assert!(other_file_stands_at(&from, &other).unwrap());
    assert!(other_file_stands_at(&from, &link).unwrap());
}

/// A name the folder does not list, which opens a file other than the moved
/// one, is taken. Only a file system that folds case opens a file under a
/// name its folder does not list, so no other one can hold this.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn another_file_in_another_case_is_taken() {
    let temp = tempfile::tempdir().unwrap();
    let from = temp.path().join("player.txt");
    std::fs::write(&from, "player").unwrap();
    std::fs::write(temp.path().join("enemy.txt"), "enemy").unwrap();

    assert!(other_file_stands_at(&from, &temp.path().join("Enemy.txt")).unwrap());
}

/// Only the file name may change case: the same file reached through its
/// folder's name in another case is taken. Only a file system that folds
/// case opens a folder under a name in another case, so no other one can
/// hold this.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_folder_name_in_another_case_is_taken() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("custom");
    std::fs::create_dir_all(&folder).unwrap();
    let from = folder.join("player.txt");
    std::fs::write(&from, "player").unwrap();

    assert!(other_file_stands_at(&from, &temp.path().join("Custom").join("Player.txt")).unwrap());
}
