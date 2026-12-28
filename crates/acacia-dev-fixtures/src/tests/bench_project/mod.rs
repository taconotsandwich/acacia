use super::*;

#[test]
fn copy_clean_project_tree_strips_caches_and_vcs_state() {
    let scratch = tempfile::tempdir().unwrap();
    let src = scratch.path().join("src");
    let dst = scratch.path().join("dst");
    fs::create_dir_all(src.join("assets/worlds")).unwrap();
    fs::create_dir_all(src.join("caches/imports")).unwrap();
    fs::create_dir_all(src.join(".acacia/editor")).unwrap();
    fs::create_dir_all(src.join(".git/objects")).unwrap();
    fs::write(src.join("test.acaprj"), "[engine.packages]\nenabled = []\n").unwrap();
    fs::write(src.join("assets/worlds/main.acacia"), "world\n").unwrap();
    fs::write(src.join("caches/imports/stale.bin"), "stale").unwrap();
    fs::write(src.join(".acacia/editor/session.json"), "{}").unwrap();
    fs::write(src.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();

    copy_clean_project_tree(&src, &dst).unwrap();
    validate_project_layout(&dst).unwrap();
    assert!(dst.join("assets/worlds/main.acacia").is_file());
    assert!(!dst.join("caches").exists());
    assert!(!dst.join(".acacia").exists());
    assert!(!dst.join(".git").exists());
}
