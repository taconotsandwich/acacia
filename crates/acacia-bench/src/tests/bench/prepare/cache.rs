use super::*;
use crate::bench::storage::Program;

fn artifact(home: &Path, id: &str) -> Artifact {
    let directory = home.join("artifacts").join(id);
    fs::create_dir_all(directory.join("fixture")).unwrap();
    fs::write(directory.join("program"), b"fixed executable").unwrap();
    fs::write(directory.join("fixture/input"), b"prepared bytes").unwrap();
    Artifact {
        id: id.into(),
        directory: directory.clone(),
        provenance: "source".into(),
        fingerprint: BTreeMap::new(),
        programs: vec![Program {
            target: "workload".into(),
            executable: directory.join("program"),
            arguments: Vec::new(),
            environment: BTreeMap::new(),
            working_directory: directory,
        }],
    }
}

#[test]
fn reuse_requires_matching_key_and_complete_unchanged_inventory() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "prepared-artifact");
    let path = home.join("prepared/workload.json");
    store(home, &path, "configuration".into(), &artifact).unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_some());
    assert!(read(home, &path, "changed").unwrap().is_none());

    let extra = artifact.programs[0].working_directory.join("fixture/extra");
    fs::write(&extra, b"newly generated input").unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_none());
    fs::remove_file(extra).unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_some());

    fs::remove_file(artifact.programs[0].working_directory.join("fixture/input")).unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_none());
}

#[test]
fn matching_content_is_shared_across_artifacts() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let first = artifact(home, "first");
    let second = artifact(home, "second");
    store(home, &home.join("prepared/first.json"), "first".into(), &first).unwrap();
    store(home, &home.join("prepared/second.json"), "second".into(), &second).unwrap();
    assert_eq!(
        fs::read_dir(storage::namespace::global(home).join("objects"))
            .unwrap()
            .count(),
        2
    );
    let left: BTreeMap<String, String> =
        storage::read(&first.programs[0].working_directory.join("objects.json")).unwrap();
    let right: BTreeMap<String, String> =
        storage::read(&second.programs[0].working_directory.join("objects.json")).unwrap();
    assert_eq!(left, right);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::metadata(&first.programs[0].executable).unwrap().ino(),
            fs::metadata(&second.programs[0].executable).unwrap().ino()
        );
    }
}

#[test]
fn corrupt_shared_objects_are_detected_and_repaired_from_new_preparation() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let first = artifact(home, "first");
    let first_manifest = home.join("prepared/first.json");
    store(home, &first_manifest, "first".into(), &first).unwrap();
    let prepared: Prepared = storage::read(&first_manifest).unwrap();
    let object = storage::namespace::global(home)
        .join("objects")
        .join(&prepared.files[&Path::new("fixture").join("input").to_string_lossy().into_owned()]);
    fs::write(&object, b"corrupted shared input").unwrap();
    assert!(read(home, &first_manifest, "first").unwrap().is_none());

    let second = artifact(home, "second");
    let second_manifest = home.join("prepared/second.json");
    store(home, &second_manifest, "second".into(), &second).unwrap();
    assert!(read(home, &second_manifest, "second").unwrap().is_some());
    assert_eq!(fs::read(&object).unwrap(), b"prepared bytes");
    assert_eq!(
        fs::read(second.programs[0].working_directory.join("fixture/input")).unwrap(),
        b"prepared bytes"
    );
    assert!(read(home, &first_manifest, "first").unwrap().is_none());
}

#[test]
fn corrupt_object_inventory_cannot_validate_a_cached_preparation() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "prepared-artifact");
    let path = home.join("prepared/workload.json");
    store(home, &path, "configuration".into(), &artifact).unwrap();
    fs::write(artifact.programs[0].working_directory.join("objects.json"), b"{}").unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_none());
}

#[test]
fn malformed_cache_manifests_and_missing_artifacts_are_refreshed() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let path = home.join("prepared/workload.json");
    assert!(read(home, &path, "configuration").unwrap().is_none());
    let artifact = artifact(home, "prepared-artifact");
    store(home, &path, "configuration".into(), &artifact).unwrap();
    fs::remove_dir_all(&artifact.programs[0].working_directory).unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_none());
    fs::write(&path, b"{").unwrap();
    assert!(read(home, &path, "configuration").unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn executable_permissions_participate_in_object_identity() {
    use std::os::unix::fs::PermissionsExt;
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let first = artifact(home, "first");
    let second = artifact(home, "second");
    fs::set_permissions(&first.programs[0].executable, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&second.programs[0].executable, fs::Permissions::from_mode(0o644)).unwrap();
    store(home, &home.join("prepared/first.json"), "first".into(), &first).unwrap();
    store(home, &home.join("prepared/second.json"), "second".into(), &second).unwrap();
    assert_eq!(
        fs::read_dir(storage::namespace::global(home).join("objects"))
            .unwrap()
            .count(),
        3
    );
    assert_eq!(
        fs::metadata(&first.programs[0].executable)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        fs::metadata(&second.programs[0].executable)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
}

#[cfg(unix)]
#[test]
fn absolute_prepared_symlinks_are_rejected() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "prepared-artifact");
    std::os::unix::fs::symlink("/etc/hosts", artifact.programs[0].working_directory.join("external")).unwrap();
    assert!(
        store(home, &home.join("prepared/workload.json"), "key".into(), &artifact)
            .unwrap_err()
            .contains("symlink")
    );
}

#[test]
fn retained_references_validate_without_the_latest_prepared_manifest() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "baseline-artifact");
    let manifest = home.join("prepared/workload.json");
    store(home, &manifest, "configuration".into(), &artifact).unwrap();
    fs::remove_file(&manifest).unwrap();
    verify_artifact(home, &artifact).unwrap();

    fs::write(
        artifact.programs[0].working_directory.join("fixture/input"),
        b"mutated baseline fixture",
    )
    .unwrap();
    let error = verify_artifact(home, &artifact).unwrap_err();
    assert!(error.contains("baseline-artifact"));
    assert!(error.contains("input"));
    assert!(error.contains("changed"));
}

#[test]
fn retained_references_check_missing_inputs_and_changed_pool_objects() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "baseline-artifact");
    let manifest = home.join("prepared/workload.json");
    store(home, &manifest, "configuration".into(), &artifact).unwrap();
    let prepared: Prepared = storage::read(&manifest).unwrap();
    let input = artifact.programs[0].working_directory.join("fixture/input");
    fs::remove_file(&input).unwrap();
    assert!(verify_artifact(home, &artifact).unwrap_err().contains("input"));
    let id = &prepared.files[&Path::new("fixture").join("input").to_string_lossy().into_owned()];
    fs::copy(storage::namespace::global(home).join("objects").join(id), &input).unwrap();
    verify_artifact(home, &artifact).unwrap();
    fs::write(
        storage::namespace::global(home).join("objects").join(id),
        b"corrupted object only",
    )
    .unwrap();
    let error = verify_artifact(home, &artifact).unwrap_err();
    assert!(error.contains("content object"));
    assert!(error.contains(id));
    assert!(error.contains("changed"));
}

#[cfg(unix)]
#[test]
fn internal_relative_file_and_directory_symlinks_reuse_and_verify() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "framework-artifact");
    let directory = &artifact.programs[0].working_directory;
    std::os::unix::fs::symlink("fixture/input", directory.join("input-alias")).unwrap();
    std::os::unix::fs::symlink("fixture", directory.join("current-fixture")).unwrap();
    std::os::unix::fs::symlink("../program", directory.join("fixture/host")).unwrap();
    let manifest = home.join("prepared/framework.json");
    store(home, &manifest, "framework".into(), &artifact).unwrap();
    verify_artifact(home, &artifact).unwrap();
    assert!(read(home, &manifest, "framework").unwrap().is_some());
    assert_eq!(
        fs::read_dir(storage::namespace::global(home).join("objects"))
            .unwrap()
            .count(),
        2
    );
    let objects: BTreeMap<String, String> = storage::read(&directory.join("objects.json")).unwrap();
    assert_eq!(objects.len(), 2);
    assert!(objects.values().all(|id| valid_object(id)));
    let links: BTreeMap<String, String> = storage::read(&directory.join("links.json")).unwrap();
    assert_eq!(links.len(), 3);
    assert_eq!(links["input-alias"], "fixture/input");
    assert!(
        fs::symlink_metadata(directory.join("input-alias"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn retargeted_internal_symlink_invalidates_both_cache_and_reference() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "framework-artifact");
    let directory = &artifact.programs[0].working_directory;
    let link = directory.join("input-alias");
    std::os::unix::fs::symlink("fixture/input", &link).unwrap();
    let manifest = home.join("prepared/framework.json");
    store(home, &manifest, "framework".into(), &artifact).unwrap();

    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("program", &link).unwrap();
    assert!(read(home, &manifest, "framework").unwrap().is_none());
    let error = verify_artifact(home, &artifact).unwrap_err();
    assert!(error.contains("input-alias"));
    assert!(error.contains("changed"));
}

#[cfg(unix)]
#[test]
fn relative_symlinks_cannot_escape_or_dangle() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let artifact = artifact(home, "framework-artifact");
    let directory = &artifact.programs[0].working_directory;
    fs::write(home.join("outside"), "outside prepared artifact").unwrap();
    let link = directory.join("input-alias");
    let manifest = home.join("prepared/framework.json");
    std::os::unix::fs::symlink("../../outside", &link).unwrap();
    assert!(
        store(home, &manifest, "framework".into(), &artifact)
            .unwrap_err()
            .contains("escapes")
    );
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("missing", &link).unwrap();
    assert!(
        store(home, &manifest, "framework".into(), &artifact)
            .unwrap_err()
            .contains("resolve prepared symlink")
    );
}

#[test]
fn invalid_artifact_identities_are_rejected() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let valid = artifact(home, "valid-artifact");
    let manifest = home.join("prepared/workload.json");

    for bad_id in ["", "bad/id", "bad.id"] {
        let mut invalid = valid.clone();
        invalid.id = bad_id.into();
        assert!(
            store(home, &manifest, "configuration".into(), &invalid)
                .unwrap_err()
                .contains("invalid prepared artifact identity"),
            "store {bad_id:?}"
        );
        assert!(
            verify_artifact(home, &invalid)
                .unwrap_err()
                .contains("invalid retained artifact identity"),
            "verify {bad_id:?}"
        );
    }

    store(home, &manifest, "configuration".into(), &valid).unwrap();
    for bad_id in ["", "bad/id"] {
        let mut stored: Prepared = storage::read(&manifest).unwrap();
        stored.artifact.id = bad_id.into();
        storage::write(&manifest, &stored).unwrap();
        assert!(
            read(home, &manifest, "configuration").unwrap().is_none(),
            "read {bad_id:?}"
        );
    }
}
