use super::*;
use crate::bench::{prepare::cache, storage::ProgramValue};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

fn snapshot(home: &Path, id: &str) -> Artifact {
    let directory = home.join("artifacts").join(id);
    fs::create_dir_all(directory.join("fixture")).unwrap();
    fs::create_dir_all(crate::bench::storage::namespace::global(home).join("objects")).unwrap();
    fs::write(directory.join("program"), "prepared program").unwrap();
    fs::write(directory.join("fixture/input"), "prepared fixture").unwrap();
    let mut objects = BTreeMap::new();
    for relative in [PathBuf::from("program"), Path::new("fixture").join("input")] {
        let path = directory.join(&relative);
        let mut bytes = fs::read(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            bytes.extend(
                fs::metadata(&path)
                    .unwrap()
                    .permissions()
                    .mode()
                    .to_le_bytes(),
            );
        }
        let object: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fs::hard_link(
            &path,
            crate::bench::storage::namespace::global(home)
                .join("objects")
                .join(&object),
        )
        .unwrap();
        objects.insert(relative.to_str().unwrap().to_owned(), object);
    }
    fs::write(
        directory.join("objects.json"),
        serde_json::to_vec(&objects).unwrap(),
    )
    .unwrap();
    fs::write(directory.join("links.json"), b"{}").unwrap();
    Artifact {
        id: id.into(),
        directory: directory.clone(),
        provenance: "snapshot-source".into(),
        fingerprint: BTreeMap::new(),
        programs: vec![Program {
            target: "fixture-workload".into(),
            executable: directory.join("program"),
            arguments: vec![ProgramValue::path(directory.join("fixture"))],
            environment: BTreeMap::from([(
                "ACACIA_BENCH_FIXTURE".into(),
                ProgramValue::path(directory.join("fixture")),
            )]),
            working_directory: directory,
        }],
    }
}

#[test]
fn candidate_and_reference_share_an_artifact_identity_without_sharing_mutable_workspaces() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let candidate = snapshot(home, "prepared");
    let mut reference = candidate.clone();
    cache::pin_at(&mut reference, &home.join("artifacts/reference-prepared")).unwrap();
    assert_eq!(candidate.id, reference.id);
    assert_ne!(candidate.directory, reference.directory);
    let workspace = Workspace::new(home, "paired").unwrap();
    let candidate_programs = workspace.prepare(home, &candidate, "candidate").unwrap();
    let reference_programs = workspace.prepare(home, &reference, "reference").unwrap();
    let candidate = &candidate_programs[0];
    let reference = &reference_programs[0];
    assert_ne!(candidate.working_directory, reference.working_directory);
    fs::write(
        candidate.working_directory.join("fixture/input"),
        "candidate mutation",
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(reference.working_directory.join("fixture/input")).unwrap(),
        "prepared fixture"
    );
    assert_eq!(
        fs::read_to_string(home.join("artifacts/prepared/fixture/input")).unwrap(),
        "prepared fixture"
    );
    assert_eq!(
        candidate.arguments[0].render().unwrap(),
        candidate.working_directory.join("fixture").as_os_str()
    );
    assert_eq!(
        reference.arguments[0].render().unwrap(),
        reference.working_directory.join("fixture").as_os_str()
    );
}

#[test]
fn an_existing_partial_snapshot_is_rejected_without_relocating_the_artifact() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let mut artifact = snapshot(home, "prepared");
    let source = artifact.directory.clone();
    let destination = home.join("baseline-inputs/prepared");
    fs::create_dir_all(&destination).unwrap();
    let error = cache::pin_at(&mut artifact, &destination).unwrap_err();
    assert!(error.contains("differs from source"));
    assert!(error.contains(destination.to_str().unwrap()));
    assert_eq!(artifact.directory, source);
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    fs::remove_dir(&destination).unwrap();
    cache::pin_at(&mut artifact, &destination).unwrap();
    assert_eq!(artifact.directory, destination);
    cache::verify_artifact(home, &artifact).unwrap();
}

#[test]
fn complete_pinned_snapshots_are_reused_without_leaving_staging_directories() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let original = snapshot(home, "prepared");
    let destination = home.join("baseline-inputs/prepared");
    let mut first = original.clone();
    cache::pin_at(&mut first, &destination).unwrap();
    cache::verify_artifact(home, &first).unwrap();
    let mut again = original;
    cache::pin_at(&mut again, &destination).unwrap();
    cache::verify_artifact(home, &again).unwrap();
    assert_eq!(
        fs::read_dir(home.join("baseline-inputs")).unwrap().count(),
        1
    );
    assert_eq!(again.directory, first.directory);
}

#[cfg(unix)]
#[test]
fn failed_snapshot_staging_leaves_no_partial_destination_or_temporary_directory() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let mut artifact = snapshot(home, "prepared");
    std::os::unix::fs::symlink("missing", artifact.directory.join("broken")).unwrap();
    let destination = home.join("baseline-inputs/prepared");
    assert!(cache::pin_at(&mut artifact, &destination).is_err());
    assert!(!destination.exists());
    assert_eq!(
        fs::read_dir(home.join("baseline-inputs")).unwrap().count(),
        0
    );
}
