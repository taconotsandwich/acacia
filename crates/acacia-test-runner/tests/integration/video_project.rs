use crate::support::{import_worker, project as project_support};
use acacia_test::TestHost;
use acacia_test_runner::TestRunRequest;
use std::{fs, path::Path};

mod pictures;

#[test]
#[ignore = "builds and runs the packaged desktop Player with rendered video and native audio output"]
fn packaged_video_renders_streams_and_releases_its_output() {
    let revision = qualification_revision();
    let directory = project_support::QualificationDirectory::new(
        "ACACIA_VIDEO_PLAYER_PROJECT",
        "video-player-acceptance",
    );
    let project = &directory.project;
    write_project(project);
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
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
        "mixer_pcm_with_native_output",
        "pause",
        "seek",
        "ended",
        "replacement",
        "voice_cleanup",
        "cleanup",
    ] {
        assert!(
            result.observations.iter().any(|item| item.name == name),
            "missing {name}: {result:#?}"
        );
    }
    for (name, colors) in pictures::CAPTURES {
        let path = result
            .artifacts
            .iter()
            .find(|path| {
                Path::new(path)
                    .file_name()
                    .is_some_and(|file| file == format!("{name}.actual.png").as_str())
            })
            .unwrap_or_else(|| panic!("missing {name} capture"));
        pictures::check(
            &image::open(path).expect("read Player PNG").to_rgb8(),
            colors,
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    assert!(report.artifact_root.join("results.json").exists());
    assert_eq!(
        revision,
        qualification_revision(),
        "source changed during qualification"
    );
    fs::write(report.artifact_root.join("qualification.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "revision": revision,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "available_parallelism": std::thread::available_parallelism().unwrap().get(),
        "rendered_content": "playing, paused seek, replacement: four quadrant interiors within 12 RGB levels",
        "seek": "presented frame interval contains target after request",
        "cleanup": "sessions, decoder leases, active and scheduled mixer voices zero; native mixer PCM silent; output closed",
        "audio_evidence": "mixer PCM and healthy native backend, not physical loopback",
    })).unwrap()).unwrap();
}

fn qualification_revision() -> String {
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert!(
        git(&["status", "--porcelain", "--untracked-files=no"]).is_empty(),
        "qualify a committed tree"
    );
    git(&["rev-parse", "HEAD"])
}

fn write_project(project: &Path) {
    let root = dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    for directory in ["scripts/src", "assets/worlds", "assets/ui", "assets/videos"] {
        fs::create_dir_all(project.join(directory)).unwrap();
    }
    acacia_project::cargo_workspace::write_default(project, &["scripts"]).unwrap();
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
        "[package]\nname = \"video-player-acceptance\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nacacia-tests = [\"dep:acacia-test\"]\n[dependencies]\n",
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
    for name in ["stereo", "mono"] {
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("tests/integration/video_project/{name}.webm")),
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
    // An empty registry serializes `assets = []`; it cannot also declare
    // `[[assets]]`. Preserve the schema and existing entries in both cases.
    let existing = write.registry_mut().to_toml().unwrap();
    let existing = existing.replace("assets = []\n", "");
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
        existing
    );
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&registry).unwrap();
    write.commit().unwrap();
    id
}

#[test]
fn fresh_qualification_project_keeps_its_imported_document_identity() {
    let directory = tempfile::tempdir().unwrap();
    write_project(directory.path());
    let manifest = acacia_project::cargo_workspace::load(directory.path()).unwrap();
    assert_eq!(
        manifest["workspace"]["members"][0].as_str(),
        Some("scripts")
    );
    let first = document_id(directory.path());
    write_project(directory.path());
    assert_eq!(document_id(directory.path()), first);
    let world = fs::read_to_string(directory.path().join("assets/worlds/video.acacia")).unwrap();
    assert!(world.contains(&first));
    let mut write = acacia_asset::ProjectImportStore::begin_write(directory.path()).unwrap();
    let entry = write
        .registry_mut()
        .lookup_by_path("assets/ui/video.html")
        .unwrap();
    assert_eq!(entry.importer().unwrap().importer_id(), "ui-document");
}
