use std::{
    env, fs,
    path::{Component, Path, PathBuf},
    sync::atomic::Ordering,
    time::Instant,
};

use acacia_test::{FailureKind, TestFailure, TestHost};
use acacia_test_runner::{
    TestBuildRequest, TestImage, TestRunRequest, TestRunner, TestRuntime, TestTarget,
};
use serde::{Deserialize, Serialize};

use acacia_test_runner::stage_fresh_import_worker;
#[path = "../tests/integration/video_project/pictures.rs"]
mod pictures;

#[derive(Deserialize, Serialize)]
struct Prepared {
    project: PathBuf,
    native: TestImage,
    player: TestImage,
    revision: String,
}

pub fn prepare(root: &Path, destination: &Path) -> Result<PathBuf, String> {
    if env::var_os("ACACIA_BENCH_RUN").is_some()
        || !destination.is_absolute()
        || destination.exists()
    {
        return Err("packaged video preparation requires a fresh absolute directory".into());
    }
    let root = dunce::canonicalize(root).map_err(|error| error.to_string())?;
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let project = destination.join("project");
    write_project(&root, &project);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let canceled = Default::default();
    let native = acacia_test_runner::project_image(
        &project,
        TestBuildRequest::default(),
        &Default::default(),
        &canceled,
    )
    .map_err(|error| format!("prepare native video script image: {error}"))?;
    let image = native.clone();
    let cases = TestRunner::with_builder(move |_, _, _| Ok(image.clone()))
        .discover(&project, Default::default())
        .map_err(|error| format!("discover prepared video case: {error}"))?;
    if cases.len() != 1 {
        return Err(format!(
            "expected one packaged video case, got {}",
            cases.len()
        ));
    }
    stage_fresh_import_worker(&project);
    if !staged_import_worker()?.is_file() {
        return Err("prepared import worker is missing".into());
    }
    let player = acacia_test_runner::project_image(
        &project,
        TestBuildRequest {
            host: TestHost::Player,
            ..Default::default()
        },
        &Default::default(),
        &canceled,
    )
    .map_err(|error| format!("prepare packaged video Player: {error}"))?;
    let prepared = Prepared {
        revision: qualification_revision(&root)?,
        project: PathBuf::from("project"),
        native: retain_image(&native, destination, "native")?,
        player: retain_image(&player, destination, "player")?,
    };
    let path = destination.join("prepared.json");
    fs::write(
        &path,
        serde_json::to_vec_pretty(&prepared).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    validate_images(&load_prepared(&path)?)?;
    Ok(path)
}

pub fn execute(path: &Path, measured: bool) -> Result<(), String> {
    let prepared = load_prepared(path)?;
    validate_images(&prepared)?;
    if !staged_import_worker()?.is_file() {
        return Err("prepared import worker is missing beside the current executable".into());
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !measured && prepared.revision != qualification_revision(&source)? {
        return Err("source revision changed after preparing packaged video".into());
    }
    let project = prepared
        .project
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let expected_project = project.clone();
    let native = prepared.native.clone();
    let player = prepared.player.clone();
    let runner = TestRunner::with_builder(move |project, request, canceled| {
        if canceled.load(Ordering::Acquire) {
            return Err(TestFailure::new(
                FailureKind::Canceled,
                "packaged video canceled",
            ));
        }
        if project != expected_project
            || request.target != TestTarget::Native
            || request.runtime != TestRuntime::Default
        {
            return Err(TestFailure::assertion(
                "packaged video requested an unprepared image",
            ));
        }
        match request.host {
            TestHost::App => Ok(native.clone()),
            TestHost::Player => Ok(player.clone()),
            TestHost::Editor => Err(TestFailure::assertion(
                "packaged video has no prepared editor image",
            )),
        }
    });
    let mut request = TestRunRequest::new(&project);
    request.host = Some(TestHost::Player);
    request.artifact_root = Some(
        path.parent()
            .ok_or("prepared video marker has no parent")?
            .join("runs")
            .join(uuid::Uuid::new_v4().to_string()),
    );
    let started = measured.then(Instant::now);
    let report = runner
        .run(&request, |_| {})
        .map_err(|error| format!("run prepared packaged video Player: {error}"))?;
    let elapsed = started.map(|started| started.elapsed());
    if !measured && prepared.revision != qualification_revision(&source)? {
        return Err("source revision changed during packaged video qualification".into());
    }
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
    fs::write(report.artifact_root.join("qualification.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "revision": prepared.revision,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "available_parallelism": std::thread::available_parallelism().unwrap().get(),
        "rendered_content": "playing, paused seek, replacement: four quadrant interiors within 12 RGB levels",
        "seek": "presented frame interval contains target after request",
        "cleanup": "sessions, decoder leases, active and scheduled mixer voices zero; native mixer PCM silent; output closed",
        "audio_evidence": "mixer PCM and healthy native backend, not physical loopback",
    })).unwrap()).unwrap();

    if let Some(elapsed) = elapsed {
        acacia_benchmark_support::set_case("video.packaged-player");
        acacia_benchmark_support::record_measurement("nanoseconds", elapsed.as_secs_f64() * 1e9);
    }
    Ok(())
}

fn load_prepared(path: &Path) -> Result<Prepared, String> {
    let mut prepared: Prepared =
        serde_json::from_slice(&fs::read(path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let directory = path.parent().ok_or("prepared video marker has no parent")?;
    prepared.project = resolve_relative(directory, &prepared.project)?;
    prepared.native = resolve_image(directory, &prepared.native)?;
    prepared.player = resolve_image(directory, &prepared.player)?;
    Ok(prepared)
}

pub fn retain_image(
    image: &TestImage,
    destination: &Path,
    name: &str,
) -> Result<TestImage, String> {
    let source = if image.artifact.is_dir() {
        image.artifact.as_path()
    } else {
        image
            .artifact
            .parent()
            .ok_or("video image has no directory")?
    };
    let relative = PathBuf::from("images").join(name);
    copy_image_tree(source, source, &destination.join(&relative))?;
    let map = |path: &Path| {
        path.strip_prefix(source)
            .map(|path| relative.join(path))
            .map_err(|_| "video image executable is outside its artifact".to_owned())
    };
    Ok(TestImage {
        target: image.target,
        artifact: map(&image.artifact)?,
        executable: image.executable.as_deref().map(map).transpose()?,
        bundle_id: image.bundle_id.clone(),
    })
}

pub fn resolve_image(directory: &Path, image: &TestImage) -> Result<TestImage, String> {
    Ok(TestImage {
        target: image.target,
        artifact: resolve_relative(directory, &image.artifact)?,
        executable: image
            .executable
            .as_deref()
            .map(|path| resolve_relative(directory, path))
            .transpose()?,
        bundle_id: image.bundle_id.clone(),
    })
}

fn resolve_relative(directory: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("prepared video path is not fixture-relative".into());
    }
    let directory = dunce::canonicalize(directory).map_err(|error| error.to_string())?;
    let path = dunce::canonicalize(directory.join(relative)).map_err(|error| error.to_string())?;
    if !path.starts_with(&directory) {
        return Err("prepared video path escapes the fixture".into());
    }
    Ok(path)
}

fn copy_image_tree(root: &Path, source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(source).map_err(|error| error.to_string())?;
        if target.is_absolute()
            || !dunce::canonicalize(source)
                .map_err(|error| error.to_string())?
                .starts_with(dunce::canonicalize(root).map_err(|error| error.to_string())?)
        {
            return Err("video image contains a nonrelocatable symlink".into());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, destination).map_err(|error| error.to_string())?;
        #[cfg(windows)]
        if source.is_dir() {
            std::os::windows::fs::symlink_dir(target, destination)
                .map_err(|error| error.to_string())?;
        } else {
            std::os::windows::fs::symlink_file(target, destination)
                .map_err(|error| error.to_string())?;
        }
    } else if metadata.is_dir() {
        fs::create_dir_all(destination).map_err(|error| error.to_string())?;
        for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            copy_image_tree(root, &entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        fs::copy(source, destination).map_err(|error| error.to_string())?;
    } else {
        return Err("video image contains an unsupported artifact".into());
    }
    Ok(())
}

fn staged_import_worker() -> Result<PathBuf, String> {
    Ok(env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name(format!("acacia-import-worker{}", env::consts::EXE_SUFFIX)))
}

fn validate_images(prepared: &Prepared) -> Result<(), String> {
    if !prepared.project.join("acacia.toml").is_file() {
        return Err("prepared packaged video fixture is missing".into());
    }
    for (name, image) in [("native", &prepared.native), ("Player", &prepared.player)] {
        if image.target != TestTarget::Native
            || !image.artifact.exists()
            || !image.executable.as_ref().is_some_and(|path| path.is_file())
        {
            return Err(format!("prepared video {name} image is missing"));
        }
    }
    Ok(())
}

fn qualification_revision(root: &Path) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err("read packaged video source revision".into());
    }
    String::from_utf8(output.stdout)
        .map(|revision| revision.trim().to_owned())
        .map_err(|error| error.to_string())
}

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    match arguments.next().as_deref().and_then(|value| value.to_str()) {
        Some("prepare") => {
            let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
            let destination =
                PathBuf::from(arguments.next().ok_or("missing preparation directory")?);
            if arguments.next().is_some() {
                return Err("unexpected preparation argument".into());
            }
            println!("{}", prepare(&root, &destination)?.display());
            Ok(())
        }
        Some("run") => {
            let prepared = PathBuf::from(arguments.next().ok_or("missing prepared video marker")?);
            if arguments.next().is_some() {
                return Err("unexpected execution argument".into());
            }
            execute(&prepared.join("prepared.json"), true)
        }
        _ => Err("usage: video_packaged prepare ROOT DESTINATION | run DESTINATION".into()),
    }
}

pub fn write_project(root: &Path, project: &Path) {
    let root = dunce::canonicalize(root).unwrap();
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
        include_str!("../tests/integration/video_project/scripts.rs.in"),
    )
    .unwrap();
    fs::write(
        project.join("assets/worlds/video.acacia"),
        include_str!("../tests/integration/video_project/video.acacia")
            .replace("$DOCUMENT_ID", &document_id(project)),
    )
    .unwrap();
    fs::write(project.join("assets/ui/video.html"), r#"<Panel style="width: 100%; height: 100%; background-color: #101010; align-items: center; justify-content: center;"><Video id="picture" src="project://assets/videos/stereo.webm" autoplay="true" loop="true" style="width: 512px; height: 512px;" /></Panel>"#).unwrap();
    for name in ["stereo", "mono"] {
        fs::copy(
            root.join(format!(
                "crates/acacia-test-runner/tests/integration/video_project/{name}.webm"
            )),
            project.join(format!("assets/videos/{name}.webm")),
        )
        .unwrap();
    }
}

pub fn document_id(project: &Path) -> String {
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
