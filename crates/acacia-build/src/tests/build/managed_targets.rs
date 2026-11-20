use super::*;

#[test]
fn dropped_targets_release_the_lease_a_spawning_child_still_shares() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Directory.Build.targets");
    let crashed = InjectedTargets::create(path.clone(), b"<Project />").unwrap();
    // A child forked by another thread holds this copy until it execs.
    let child_copy = crashed._lease.as_ref().unwrap().file().try_clone().unwrap();
    drop(crashed);

    let recovered = InjectedTargets::create(path.clone(), b"<Project />").unwrap();
    drop(child_copy);
    recovered.cleanup().unwrap();
    assert!(!path.exists());
}

#[test]
fn a_receipt_identifies_the_open_file_and_rejects_a_hard_link() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("receipt");
    let file = open_lease(&path).unwrap();
    let opened = Identity::of(&file).unwrap();
    assert!(opened.same_file(&Identity::at(&path).unwrap()));
    assert!(opened.has_single_link());
    std::fs::hard_link(&path, dir.path().join("alias")).unwrap();
    assert!(!Identity::of(&file).unwrap().has_single_link());
    assert!(!Identity::at(&path).unwrap().has_single_link());
}

#[test]
fn a_replaced_state_directory_cannot_validate_a_lease() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    std::fs::create_dir(&state).unwrap();
    let identity = Identity::at(&state).unwrap();
    std::fs::rename(&state, dir.path().join("previous")).unwrap();
    std::fs::create_dir(&state).unwrap();
    let path = state.join("receipt");
    let file = open_lease(&path).unwrap();
    assert!(validate_lease(&state, &identity, &path, &file).is_err());
}
