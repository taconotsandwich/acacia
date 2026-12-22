use std::{fs, sync::atomic::AtomicBool};

use acacia_editor_protocol::jobs::{JobStatus, JobStore};
use serde_json::json;

use super::*;
use crate::tests::read_back;

#[cfg(feature = "acacia-rendering3d")]
fn scene_source() -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "room"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Probes"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.ProbeVolume]
mode = "Baked"
size = [2.0, 1.0, 1.0]
spacing = 1.0
blend_distance = 0.5
priority = 0
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn bake_lighting_writes_each_volume_beside_the_scene() {
    let project = tempfile::tempdir().unwrap();
    let scene = project.path().join("scenes/room.acacia");
    fs::create_dir(project.path().join("scenes")).unwrap();
    fs::write(&scene, scene_source()).unwrap();
    let profile = project.path().join("fast.acaciadata");
    fs::write(
        &profile,
        "type = \"LightingBakeProfileAsset\"\nsamples = 4\nbounces = 1\n",
    )
    .unwrap();

    cmd_bake_lighting(project.path(), &scene, Some(&profile)).unwrap();

    let written = project
        .path()
        .join("scenes/room.lighting-probes-00000000-0000-0000-0000-000000000010.acaciadata");
    let source = fs::read_to_string(written).unwrap();
    let data = acacia_light3d::ProbeVolumeData::from_source(&source).unwrap();
    assert_eq!(data.counts(), [3, 2, 2]);
    assert_eq!(data.rgba16_float().len(), 12 * 5 * 4);
}

#[test]
fn bake_lighting_reports_bad_profiles_and_missing_scenes() {
    let project = tempfile::tempdir().unwrap();
    let scene = project.path().join("absent.acacia");
    let bad = project.path().join("bad.acaciadata");
    fs::write(&bad, "type = \"Other\"\n").unwrap();

    let missing = cmd_bake_lighting(project.path(), &scene, None).unwrap_err();
    assert!(matches!(missing, CliError::LightingBake(_)));
    let rejected = cmd_bake_lighting(project.path(), &scene, Some(&bad)).unwrap_err();
    assert!(matches!(
        rejected,
        CliError::LightingProfileParse { path, .. } if path == bad
    ));
    let absent = project.path().join("absent.acaciadata");
    let unread = cmd_bake_lighting(project.path(), &scene, Some(&absent)).unwrap_err();
    assert!(matches!(
        unread,
        CliError::LightingProfileRead { path, .. } if path == absent
    ));
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 1);
}

#[test]
fn a_bake_route_without_a_scene_fails_and_a_cancelled_one_ends_cancelled() {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'baked'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let reply = routes::run(
        api::PROJECT_LIGHTING_BAKE,
        Some(project.path()),
        json!({}),
        Arc::default(),
        None,
    )
    .unwrap();
    assert!(matches!(reply.error, Some(CliError::LightingSceneRequired)));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Failed);

    let reply = routes::run(
        api::PROJECT_LIGHTING_BAKE,
        Some(project.path()),
        json!({"scene":"room.acacia"}),
        Arc::new(AtomicBool::new(true)),
        None,
    )
    .unwrap();
    assert!(matches!(reply.error, Some(CliError::Cancelled)));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(job.cancellation_requested);
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn a_bake_route_records_the_files_it_wrote_and_the_warnings_it_raised() {
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'baked'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    fs::create_dir(project.path().join("scenes")).unwrap();
    fs::write(project.path().join("scenes/room.acacia"), scene_source()).unwrap();
    fs::write(
        project.path().join("fast.acaciadata"),
        "type = \"LightingBakeProfileAsset\"\nsamples = 4\nbounces = 1\n",
    )
    .unwrap();

    let reply = routes::run(
        api::PROJECT_LIGHTING_BAKE,
        Some(project.path()),
        json!({"scene":"scenes/room.acacia","profile":"fast.acaciadata"}),
        Arc::default(),
        None,
    )
    .unwrap();

    assert!(reply.error.is_none(), "{:?}", reply.error);
    let value = reply.value.unwrap();
    let written = project
        .path()
        .join("scenes/room.lighting-probes-00000000-0000-0000-0000-000000000010.acaciadata");
    assert_eq!(value["written"], json!([written.display().to_string()]));
    assert_eq!(value["warnings"], json!([]));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.result.unwrap()["value"], read_back(&value));
}
