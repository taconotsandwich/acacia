use std::fs;

use super::*;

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

fn message(result: Result<(), CliError>) -> String {
    match result {
        Err(CliError::Other(message)) => message,
        other => panic!("expected a CLI error, got {other:?}"),
    }
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn bake_lighting_writes_each_volume_beside_the_scene() {
    let project = tempfile::tempdir().unwrap();
    let scene = project.path().join("scenes/room.acacia");
    fs::create_dir(project.path().join("scenes")).unwrap();
    fs::write(&scene, scene_source()).unwrap();
    let profile = project.path().join("fast.acaciadata");
    fs::write(&profile, "type = \"LightingBakeProfile\"\nsamples = 4\nbounces = 1\n").unwrap();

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

    let missing = message(cmd_bake_lighting(project.path(), &scene, None));
    assert!(
        missing.starts_with(&format!("failed to read {}:", scene.display())),
        "{missing}"
    );
    let rejected = message(cmd_bake_lighting(project.path(), &scene, Some(&bad)));
    assert!(
        rejected.starts_with(&format!(
            "{}: a lighting bake profile needs `type = \"LightingBakeProfile\"`",
            bad.display()
        )),
        "{rejected}"
    );
    let absent = project.path().join("absent.acaciadata");
    let unread = message(cmd_bake_lighting(project.path(), &scene, Some(&absent)));
    assert!(
        unread.starts_with(&format!("failed to read {}:", absent.display())),
        "{unread}"
    );
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 1);
}
