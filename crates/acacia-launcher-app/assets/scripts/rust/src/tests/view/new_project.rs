use super::*;

#[test]
fn name_problem_says_why_a_name_cannot_be_created() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("projects");
    std::fs::create_dir_all(root.join("taken")).unwrap();

    assert_eq!(
        name_problem(&root, "  ").as_deref(),
        Some("Enter a project name to continue")
    );
    for name in ["My Game", "my_game", "game--name"] {
        assert!(
            name_problem(&root, name).unwrap().contains("lowercase letters"),
            "{name}"
        );
    }
    assert_eq!(
        name_problem(&root, "taken").as_deref(),
        Some("A folder named 'taken' already exists in the projects folder")
    );
    assert_eq!(name_problem(&root, "free"), None);
    assert_eq!(name_problem(&root, " free "), None);
}
