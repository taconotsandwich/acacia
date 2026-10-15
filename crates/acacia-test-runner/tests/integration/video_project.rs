use crate::support::{import_worker, project as project_support};
use acacia_test::TestHost;
use acacia_test_runner::TestRunRequest;
use std::{fs, path::Path};

#[test]
#[ignore = "builds and runs the packaged desktop Player with rendered video and native audio output"]
fn packaged_video_renders_streams_and_releases_its_output() {
    let directory = project_support::QualificationDirectory::new(
        "ACACIA_VIDEO_PLAYER_PROJECT",
        "video-player-acceptance",
    );
    let project = &directory.project;
    write_project(project);
    let runner = project_support::runner();
    let cases = runner
        .discover(project, Default::default())
        .expect("discover video Player test");
    assert_eq!(cases.len(), 1);
    import_worker::stage_fresh_import_worker(project);
    let mut request = TestRunRequest::new(project);
    request.host = Some(TestHost::Player);
    request.artifact_root = Some(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/acacia-video-validation")
            .join(format!("player-{}", uuid::Uuid::new_v4())),
    );
    let report = runner
        .run(&request, |_| {})
        .expect("run packaged video Player");
    println!("Packaged video report: {}", report.artifact_root.display());
    assert_eq!(report.results.len(), 1, "{report:#?}");
    let result = &report.results[0];
    assert!(result.passed(), "{result:#?}");
    for name in [
        "native_audio",
        "pause",
        "seek",
        "ended",
        "replacement",
        "cleanup",
    ] {
        assert!(
            result.observations.iter().any(|item| item.name == name),
            "missing {name}: {result:#?}"
        );
    }
    assert!(
        result.artifacts.iter().any(|path| Path::new(path)
            .extension()
            .is_some_and(|extension| extension == "png")),
        "the actual Player must retain GPU readback evidence"
    );
    assert!(report.artifact_root.join("results.json").exists());
}

fn write_project(project: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    for directory in ["scripts/src", "assets/worlds", "assets/ui", "assets/videos"] {
        fs::create_dir_all(project.join(directory)).unwrap();
    }
    fs::write(
        project.join("acacia.toml"),
        r#"[project]
name = "video-player-acceptance"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs", "acacia-video"]
[native_plugins]
video_acceptance = { path = "scripts", importers = false }
[build]
startup_world = "assets/worlds/video.acacia"
"#,
    )
    .unwrap();
    let mut manifest = String::from(
        "[package]\nname = \"video-player-acceptance\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n[features]\nacacia-tests = [\"dep:acacia-test\"]\n[dependencies]\n",
    );
    for name in [
        "acacia-script-rs",
        "acacia-video",
        "acacia-audio",
        "acacia-test",
    ] {
        let path = serde_json::to_string(&root.join("crates").join(name)).unwrap();
        let options = if name == "acacia-test" {
            ", optional = true, features = [\"native\"]"
        } else {
            ""
        };
        manifest.push_str(&format!("{name} = {{ path = {path}{options} }}\n"));
    }
    fs::write(project.join("scripts/Cargo.toml"), manifest).unwrap();
    fs::write(
        project.join("scripts/src/lib.rs"),
        include_str!("video_project/scripts.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("assets/worlds/video.acacia"),
        include_str!("video_project/video.acacia").replace("$DOCUMENT_ID", &document_id(project)),
    )
    .unwrap();
    fs::write(project.join("assets/ui/video.html"), r#"<Panel style="width: 100%; height: 100%; background-color: #101010; align-items: center; justify-content: center;"><Video id="picture" src="project://assets/videos/stereo.webm" autoplay="true" loop="true" style="width: 512px; height: 512px;" /></Panel>"#).unwrap();
    for (name, fixture) in [("stereo", "stereo_audio"), ("mono", "mono_audio")] {
        fs::copy(
            root.join(format!(
                "crates/acacia-video/src/decode/fixtures/{fixture}.webm"
            )),
            project.join(format!("assets/videos/{name}.webm")),
        )
        .unwrap();
    }
}

fn document_id(project: &Path) -> String {
    let mut write = acacia_asset::ProjectImportStore::begin_write(project).unwrap();
    if let Some(entry) = write.registry_mut().lookup_by_path("assets/ui/video.html") {
        return entry.id().to_string();
    }
    let id = uuid::Uuid::new_v4().to_string();
    let registry = format!(
        r#"{}
[[assets]]
id = "{id}"
path = "assets/ui/video.html"
key = "project://assets/ui/video.html"
type_name = "acacia.uicore.compileduidocument"
[assets.importer]
importer_id = "ui-document"
[assets.importer.settings]
"#,
        write.registry_mut().to_toml().unwrap()
    );
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&registry).unwrap();
    write.commit().unwrap();
    id
}
