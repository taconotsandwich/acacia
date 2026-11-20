//! What a second project's cold Play build compiles after a first project has
//! filled the shared engine build directory. `just verify
//! editor-play-image-reuse` runs it.

use super::*;
use std::{
    ffi::OsString,
    io::{BufRead, BufReader},
    process::Stdio,
};

use crate::{
    manifest::ProjectManifest,
    native_plugins::{EngineSource, resolve_native_plugins},
};

/// The isolated home the measuring process runs in; set only for it.
const HOME: &str = "ACACIA_PLAY_IMAGE_REUSE_HOME";
/// Two prepared project directories, separated like `PATH`, measured in place
/// of the generated ones.
const PROJECTS: &str = "ACACIA_PLAY_IMAGE_REUSE_PROJECTS";

/// The units one build compiled, by owner, and whether its scripts loaded.
#[derive(Debug, Default)]
struct Build {
    engine: usize,
    third_party: usize,
    project: usize,
    scripts: usize,
    seconds: u64,
}

#[test]
#[ignore = "builds two project Play images from a cold engine build directory"]
fn a_second_project_compiles_no_engine_units() {
    let Some(home) = std::env::var_os(HOME) else {
        return measure_in_isolated_home();
    };
    let home = PathBuf::from(home);
    let cache = acacia_paths::AcaciaPaths::discover()
        .unwrap()
        .native_build_cache_dir();
    assert!(
        cache.starts_with(&home),
        "the measurement must not use the real user cache"
    );
    let projects = match std::env::var_os(PROJECTS) {
        Some(list) => std::env::split_paths(&list).collect::<Vec<_>>(),
        None => vec![project(&home, "first", 1), project(&home, "second", 2)],
    };
    assert_eq!(projects.len(), 2, "{PROJECTS} names two projects");
    let first = build(&projects[0]);
    println!("play-image-reuse first {first:?}");
    let second = build(&projects[1]);
    println!("play-image-reuse second {second:?}");
    assert!(
        first.engine > 0,
        "the first project must start from a cold engine build directory"
    );
    assert_eq!(
        (second.engine, second.third_party),
        (0, 0),
        "the second project must reuse every engine and third-party unit"
    );
    std::fs::write(home.join("measured"), "").unwrap();
}

/// Rerun this test with a fresh home, so the shared directory starts cold and
/// nothing reaches the user's cache. Cargo and rustup keep their own homes.
fn measure_in_isolated_home() {
    let root = EngineSource::editor_root()
        .unwrap()
        .join("target/acacia-dev/play-image-reuse");
    std::fs::create_dir_all(&root).unwrap();
    let home = tempfile::tempdir_in(&root).unwrap();
    let user_home = std::env::var_os("HOME").map(PathBuf::from);
    let tool_home = |variable: &str, default: &str| -> Option<OsString> {
        std::env::var_os(variable).or_else(|| Some(user_home.as_ref()?.join(default).into()))
    };
    let thread = std::thread::current();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            thread.name().unwrap(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOME, home.path())
        .env("HOME", home.path())
        .env("CARGO_NET_OFFLINE", "true");
    for variable in [
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
    ] {
        command.env_remove(variable);
    }
    for (variable, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        if let Some(path) = tool_home(variable, default) {
            command.env(variable, path);
        }
    }
    assert!(command.status().unwrap().success());
    assert!(
        home.path().join("measured").is_file(),
        "the isolated measurement must have run"
    );
}

/// A project with one Rust script crate on the engine's script API; `step`
/// keeps each project's script its own.
fn project(home: &Path, name: &str, step: u32) -> PathBuf {
    let root = home.join(name);
    let scripts = root.join("scripts");
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    crate::cargo_workspace::write_default(&root, &["scripts"]).unwrap();
    let api = EngineSource::editor_root()
        .unwrap()
        .join("crates/acacia-script-rs");
    std::fs::write(
        scripts.join("Cargo.toml"),
        format!(
            "[package]\nname = \"scripts-{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [dependencies]\nacacia-script-rs = {{ path = {:?} }}\n",
            api.to_str().unwrap()
        ),
    )
    .unwrap();
    std::fs::write(
        scripts.join("src/lib.rs"),
        format!(
            "use acacia_script_rs::{{script, ScriptCtx, Update}};\n\
             #[script]\n#[derive(Clone, Default)]\npub struct Counter {{\n    \
             #[field]\n    pub ticks: u32,\n}}\n\
             impl Update for Counter {{\n    \
             fn update(&mut self, _cx: &mut ScriptCtx) {{\n        \
             self.ticks += {step};\n    }}\n}}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"{name}\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-script-rs\"]\n\
             [native_plugins]\nscripts = {{ path = \"scripts\", importers = false }}\n"
        ),
    )
    .unwrap();
    root
}

/// Build and publish `project`'s editor Play image as the editor does, and
/// count the units Cargo compiled rather than found fresh. The project and its
/// generated image crate may sit below the engine checkout, as the generated
/// projects do, so they are told apart from it first.
fn build(project: &Path) -> Build {
    let project = project.canonicalize().unwrap();
    let manifest = ProjectManifest::load(&project).unwrap();
    let scripts = resolve_native_plugins(&project, &manifest, None, &|| false)
        .unwrap()
        .into_iter()
        .filter(|plugin| plugin.links_script_api)
        .collect::<Vec<_>>();
    let image = ProjectImageBuild::generate(
        &project,
        &scripts,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            server: false,
            mode: ScriptImageMode::Play,
            tests: false,
        },
        None,
        &|| false,
    )
    .unwrap();
    let engine = image.engine_root.canonicalize().unwrap();
    let image_root = image.root.canonicalize().unwrap();
    let owned = |path: &Path| path.starts_with(&project) || path.starts_with(&image_root);
    let mut command = image.command().unwrap();
    command
        .arg("--message-format=json-render-diagnostics")
        .stdout(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn().unwrap();
    let mut result = Build::default();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let message: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        if message["reason"] != "compiler-artifact" || message["fresh"] != false {
            continue;
        }
        let package = message["package_id"].as_str().unwrap();
        match package
            .strip_prefix("path+file://")
            .and_then(|rest| rest.split('#').next())
        {
            Some(path) if !owned(Path::new(path)) && Path::new(path).starts_with(&engine) => {
                result.engine += 1
            }
            Some(_) => result.project += 1,
            None => result.third_party += 1,
        }
    }
    assert!(child.wait().unwrap().success());
    result.seconds = started.elapsed().as_secs();
    image.publish(None, &|| false).unwrap();
    let loaded = ProjectPlayImage::load(&project).unwrap();
    let manifest: acacia_script_manifest::ScriptManifestJson =
        serde_json::from_slice(&std::fs::read(&loaded.manifest).unwrap()).unwrap();
    result.scripts = manifest.scripts.len();
    assert!(result.scripts > 0, "the project's scripts must load");
    result
}
