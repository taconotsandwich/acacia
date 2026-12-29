use acacia_project::manifest::ProjectManifest;

use super::*;

#[test]
fn cli_rename_writes_save_name_when_missing_and_keeps_folder() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("my-folder");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("old-title.acaprj"),
        "[project]\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    cmd_rename(&project_dir, "new-title", true).unwrap();

    assert!(project_dir.is_dir());
    assert!(project_dir.join("new-title.acaprj").is_file());
    assert!(!project_dir.join("old-title.acaprj").exists());
    let loaded = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(loaded.project.name, "new-title");
    assert_eq!(loaded.project.save_name.as_deref(), Some("old-title"));
    assert_eq!(loaded.project.effective_save_name(), "old-title");
}
