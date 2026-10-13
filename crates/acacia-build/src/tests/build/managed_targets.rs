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
