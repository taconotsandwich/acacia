use std::{fs, path::Path};

#[allow(
    dead_code,
    reason = "the shared fixture also defines benchmark preparation and execution"
)]
#[path = "../../examples/video_packaged.rs"]
mod benchmark;

#[test]
#[ignore = "builds and runs the packaged desktop Player with rendered video and native audio output"]
fn packaged_video_renders_streams_and_releases_its_output() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let directory = crate::support::project::QualificationDirectory::new(
        "ACACIA_VIDEO_PLAYER_PROJECT",
        "video-player-acceptance",
    );
    let destination = directory
        .project
        .join(format!("prepared-{}", uuid::Uuid::new_v4()));
    let prepared = benchmark::prepare(&root, &destination)
        .expect("prepare the packaged video correctness fixture");
    benchmark::execute(&prepared, false)
        .expect("the packaged Player preserves video, audio, state, images and cleanup");
}

#[test]
fn fresh_qualification_project_keeps_its_imported_document_identity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let directory = tempfile::tempdir().unwrap();
    benchmark::write_project(&root, directory.path());
    let manifest = acacia_project::cargo_workspace::load(directory.path()).unwrap();
    assert_eq!(
        manifest["workspace"]["members"][0].as_str(),
        Some("scripts")
    );
    let first = benchmark::document_id(directory.path());
    benchmark::write_project(&root, directory.path());
    assert_eq!(benchmark::document_id(directory.path()), first);
    let world = fs::read_to_string(directory.path().join("assets/worlds/video.acacia")).unwrap();
    assert!(world.contains(&first));
    let mut write = acacia_asset::ProjectImportStore::begin_write(directory.path()).unwrap();
    let entry = write
        .registry_mut()
        .lookup_by_path("assets/ui/video.html")
        .unwrap();
    assert_eq!(entry.importer().unwrap().importer_id(), "ui-document");
}
