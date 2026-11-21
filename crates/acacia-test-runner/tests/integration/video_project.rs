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

#[test]
fn prepared_video_images_survive_relocation_and_original_build_cleanup() {
    let builds = tempfile::tempdir().unwrap();
    let native = builds.path().join("native");
    let player = builds.path().join("Player.app");
    fs::create_dir_all(&native).unwrap();
    fs::create_dir_all(player.join("Contents/MacOS")).unwrap();
    fs::write(native.join("tests"), "native image").unwrap();
    fs::write(native.join("scripts.json"), "native metadata").unwrap();
    fs::write(player.join("Contents/MacOS/Player"), "Player image").unwrap();
    fs::write(player.join("resources.bin"), "Player resources").unwrap();
    let prepared = tempfile::tempdir().unwrap();
    let native = benchmark::retain_image(
        &acacia_test_runner::TestImage::native(native.join("tests")),
        prepared.path(),
        "native",
    )
    .unwrap();
    let player = benchmark::retain_image(
        &acacia_test_runner::TestImage {
            target: acacia_test_runner::TestTarget::Native,
            artifact: player.clone(),
            executable: Some(player.join("Contents/MacOS/Player")),
            bundle_id: None,
        },
        prepared.path(),
        "player",
    )
    .unwrap();
    let metadata = serde_json::to_vec(&[native, player]).unwrap();
    let relocated = tempfile::tempdir().unwrap();
    let destination = relocated.path().join("fixture");
    fs::create_dir(&destination).unwrap();
    fs::rename(prepared.path().join("images"), destination.join("images")).unwrap();
    builds.close().unwrap();
    let [native, player]: [acacia_test_runner::TestImage; 2] =
        serde_json::from_slice(&metadata).unwrap();
    let native = benchmark::resolve_image(&destination, &native).unwrap();
    let player = benchmark::resolve_image(&destination, &player).unwrap();
    assert_eq!(fs::read_to_string(native.artifact).unwrap(), "native image");
    assert_eq!(
        fs::read_to_string(native.executable.unwrap().with_file_name("scripts.json")).unwrap(),
        "native metadata"
    );
    assert_eq!(
        fs::read_to_string(player.executable.unwrap()).unwrap(),
        "Player image"
    );
    assert_eq!(
        fs::read_to_string(player.artifact.join("resources.bin")).unwrap(),
        "Player resources"
    );
    let escaped = acacia_test_runner::TestImage::native("../outside".into());
    assert!(
        benchmark::resolve_image(&destination, &escaped)
            .unwrap_err()
            .contains("fixture-relative")
    );
}
