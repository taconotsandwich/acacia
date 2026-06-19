//! End-to-end test of the headless keyboard-input channel: the editor's
//! `SendInput` route feeds raw device state into a live play session, and a C#
//! script reading the normal `Keyboard` API observes it. This pins the contract
//! the feature exists for -- held/level state, release, and a fresh press edge --
//! through the whole stack (route -> InputResource::drive_keyboard_held -> the
//! `acacia_input_keyboard_*` FFI -> the running script), without any game logic
//! or physics tuning that would make the assertions brittle.
//!
//! Requires the dotnet toolchain and a built `Acacia.Engine` (set
//! `ACACIA_ENGINE_DIR`, or build `dotnet/Acacia/Engine`). The CoreCLR runtime is
//! process-global, so this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! ACACIA_ENGINE_DIR=$PWD/dotnet/Acacia/Engine/bin/Debug/net10.0 \
//!   cargo test -p acacia-editor-runtime --test input_injection -- --ignored --test-threads=1
//! ```

use std::path::{Path, PathBuf};

use acacia_editor::host::{EditorHost, EditorHostRequest};
use acacia_editor::play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

const SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioCore"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Probe"
order = 0

[node.scripts.InputProbe]
X = 0.0
"#;

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

/// Engine output dir, from `ACACIA_ENGINE_DIR` or the workspace debug build.
fn engine_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        let dir = PathBuf::from(dir);
        if dir.join("Acacia.Engine.dll").exists() {
            return Some(dir);
        }
    }
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
    let dir = workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0");
    dir.join("Acacia.Engine.dll").exists().then_some(dir)
}

fn strict_coreclr_verification() -> bool {
    std::env::var_os("ACACIA_VERIFY_STRICT_CORECLR").is_some()
}

fn skip_or_fail(message: String) {
    if strict_coreclr_verification() {
        panic!("{message}");
    } else {
        eprintln!("skip: {message}");
    }
}

fn sfield<'a>(scene: &'a NodeFile, name: &str) -> Option<&'a toml::Value> {
    scene.nodes[0]
        .scripts
        .get("InputProbe")
        .and_then(|value| value.get(name))
}

fn ffloat(scene: &NodeFile, name: &str) -> f64 {
    sfield(scene, name)
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
        })
        .unwrap_or(0.0)
}

fn fbool(scene: &NodeFile, name: &str) -> bool {
    sfield(scene, name)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn fint(scene: &NodeFile, name: &str) -> i64 {
    sfield(scene, name)
        .and_then(|value| value.as_integer())
        .unwrap_or(0)
}

/// Hold `keys` for one tick, advance one frame, and read the probe back.
fn drive(backend: &mut RuntimePlayBackend, keys: &[&str]) -> NodeFile {
    let owned: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    backend.send_input(&owned).unwrap();
    backend.step(1).unwrap();
    backend.snapshot().unwrap()
}

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn injected_keys_reach_a_script_via_the_keyboard_api() {
    let Some(engine) = engine_dir() else {
        skip_or_fail("Acacia.Engine not built and ACACIA_ENGINE_DIR unset".to_string());
        return;
    };
    std::env::set_var("ACACIA_ENGINE_DIR", &engine);

    let project = std::env::temp_dir().join(format!("acacia-input-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/audio-core");
    copy_dir_all(&sample, &project);
    let _ = std::fs::remove_dir_all(project.join("obj"));
    std::fs::create_dir_all(project.join("assets/scripts")).unwrap();
    std::fs::write(
        project.join("assets/scripts/InputProbe.cs"),
        include_str!("fixtures/InputProbe.cs"),
    )
    .unwrap();
    std::fs::write(project.join("Scenes/AudioCore.scene.toml"), SCENE).unwrap();

    let mut host = EditorHost::new();
    let opened = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    );
    assert!(opened.is_success(), "open project: {opened:?}");
    let built = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Build.BuildScripts",
    ));
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }

    let scene = host.service().to_node_file().unwrap();
    let mut backend = RuntimePlayBackend::new();
    let enter = backend.enter(&scene, &project).unwrap();
    assert!(
        enter
            .logs
            .iter()
            .any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load: {:?}",
        enter.logs
    );

    // Held / level state: each tick ArrowRight is held advances X by one; the
    // hold persists across ticks without re-sending an edge.
    let s = drive(&mut backend, &["ArrowRight"]);
    assert!(fbool(&s, "RightHeld"), "ArrowRight should read as held");
    assert!((ffloat(&s, "X") - 1.0).abs() < 1e-3, "X after 1 held tick");
    let s = drive(&mut backend, &["ArrowRight"]);
    assert!(
        (ffloat(&s, "X") - 2.0).abs() < 1e-3,
        "held key keeps moving"
    );

    // Release: dropping the key from the set stops movement immediately.
    let s = drive(&mut backend, &[]);
    assert!(
        !fbool(&s, "RightHeld"),
        "released key should not read as held"
    );
    assert!(
        (ffloat(&s, "X") - 2.0).abs() < 1e-3,
        "no drift after release, X = {}",
        ffloat(&s, "X")
    );

    // A different key resolves independently.
    let s = drive(&mut backend, &["ArrowLeft"]);
    assert!(fbool(&s, "LeftHeld"));
    assert!((ffloat(&s, "X") - 1.0).abs() < 1e-3, "ArrowLeft moves back");

    // Press edge: a fresh Space press counts once; holding it does not re-count;
    // releasing and pressing again counts a second time.
    let s = drive(&mut backend, &["Space"]);
    assert!(fbool(&s, "SpaceHeld"));
    assert_eq!(fint(&s, "SpacePresses"), 1, "first Space press is an edge");
    let s = drive(&mut backend, &["Space"]);
    assert_eq!(
        fint(&s, "SpacePresses"),
        1,
        "holding Space is not a new edge"
    );
    drive(&mut backend, &[]); // release
    let s = drive(&mut backend, &["Space"]);
    assert_eq!(
        fint(&s, "SpacePresses"),
        2,
        "re-press after release is a new edge"
    );

    let _ = std::fs::remove_dir_all(&project);
}
