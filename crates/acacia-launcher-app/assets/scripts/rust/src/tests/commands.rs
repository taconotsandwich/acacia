use super::*;

#[test]
fn a_project_that_got_no_repository_says_so_only_when_one_was_asked_for() {
    let folder = std::env::temp_dir().join(format!("acacia-created-message-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let without = created_message("game", &folder, true);
    let not_asked = created_message("game", &folder, false);
    std::fs::create_dir(folder.join(".git")).unwrap();
    let with = created_message("game", &folder, true);
    std::fs::remove_dir_all(&folder).unwrap();

    assert_eq!(
        without,
        "Created game without a Git repository, because git is not installed"
    );
    assert_eq!(not_asked, "Created game");
    assert_eq!(with, "Created game");
}
