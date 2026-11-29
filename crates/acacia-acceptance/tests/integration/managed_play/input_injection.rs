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
//! ACACIA_ENGINE_DIR=$PWD/target/dotnet/bin/Acacia.Engine/Debug/net10.0 \
//!   cargo test -p acacia-acceptance --no-default-features \
//!     --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window \
//!     --test integration managed_play::input_injection -- --ignored --test-threads=1
//! ```

use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayInput, PlayModeBackend};
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

use super::managed_project;

const SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "InputInjection"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Probe"
dimension = "3d"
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

fn copy_scaffold_project(dst: &Path) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal");
    copy_dir_all(&fixture, dst);
    managed_project::enable_csharp_scripting(dst);
    managed_project::enable_packages(dst, &["acacia-input"]);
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
    let dir = workspace.join("target/dotnet/bin/Acacia.Engine/Debug/net10.0");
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

fn sfield<'a>(world: &'a NodeFile, name: &str) -> Option<&'a acacia_binary::Value> {
    world.nodes[0]
        .scripts
        .get("InputProbe")
        .and_then(|value| value.get(name))
}

fn ffloat(world: &NodeFile, name: &str) -> f64 {
    sfield(world, name)
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
        })
        .unwrap_or(0.0)
}

fn fbool(world: &NodeFile, name: &str) -> bool {
    sfield(world, name)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn fint(world: &NodeFile, name: &str) -> i64 {
    sfield(world, name)
        .and_then(|value| value.as_integer())
        .unwrap_or(0)
}

fn fstr<'a>(world: &'a NodeFile, name: &str) -> &'a str {
    sfield(world, name)
        .and_then(|value| value.as_str())
        .unwrap_or("")
}

/// Hold `keys` for one tick, advance one frame, and read the probe back.
fn drive(backend: &mut RuntimePlayBackend, keys: &[&str]) -> NodeFile {
    let owned: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    backend.send_input(PlayInput::Keys(owned)).unwrap();
    backend.step(1).unwrap();
    backend.snapshot().unwrap()
}

fn drive_text(backend: &mut RuntimePlayBackend, text: &str) -> NodeFile {
    backend
        .send_input(PlayInput::Text(text.to_owned()))
        .unwrap();
    backend.step(1).unwrap();
    backend.snapshot().unwrap()
}

fn drive_pointer(backend: &mut RuntimePlayBackend, x: f32, y: f32, buttons: &[&str]) -> NodeFile {
    let owned: Vec<String> = buttons.iter().map(|button| button.to_string()).collect();
    backend
        .send_input(PlayInput::Pointer {
            x,
            y,
            buttons: owned,
        })
        .unwrap();
    backend.step(1).unwrap();
    backend.snapshot().unwrap()
}

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn injected_keys_reach_a_script_via_the_keyboard_api() {
    crate::initialize_editor_registry();
    // The build finds the engine where engine_dir does: ACACIA_ENGINE_DIR first,
    // then the workspace's Debug output.
    if engine_dir().is_none() {
        skip_or_fail("Acacia.Engine not built and ACACIA_ENGINE_DIR unset".to_string());
        return;
    }

    let project = std::env::temp_dir().join(format!("acacia-input-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    copy_scaffold_project(&project);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        project.join("assets/scripts/csharp/InputProbe.cs"),
        include_str!("fixtures/InputProbe.cs"),
    )
    .unwrap();
    std::fs::write(project.join("assets/worlds/main.acacia"), SCENE).unwrap();

    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    );
    assert!(opened.is_success(), "open project: {opened:?}");
    let built = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Build.BuildScripts"),
    );
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }

    let world = session.to_node_file().unwrap();
    let mut backend =
        RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post", "acacia-input"]);
    let enter = backend.enter(&world, &project).unwrap();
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

    let s = drive_text(&mut backend, "Hero");
    assert_eq!(
        fstr(&s, "Text"),
        "Hero",
        "text injection reaches the text session"
    );
    assert_eq!(fint(&s, "TextEvents"), 1, "text arrives in one event");
    let s = drive_text(&mut backend, "");
    assert_eq!(fstr(&s, "Text"), "Hero", "text does not repeat");
    assert_eq!(fint(&s, "TextEvents"), 1, "empty text is not a new event");

    backend
        .send_input(PlayInput::Pointer {
            x: 320.0,
            y: 240.0,
            buttons: vec!["LeftButton".to_string()],
        })
        .unwrap();
    backend
        .send_input(PlayInput::Pointer {
            x: 320.0,
            y: 240.0,
            buttons: Vec::new(),
        })
        .unwrap();
    backend.step(1).unwrap();
    let s = backend.snapshot().unwrap();
    assert!(
        fbool(&s, "MouseLeftStarted"),
        "fast pointer click exposes a down edge"
    );
    assert!(
        !fbool(&s, "MouseLeftHeld"),
        "fast pointer click is not held once its release is applied"
    );
    assert!(
        fbool(&s, "MouseLeftCanceled"),
        "fast pointer click exposes its release in the same frame"
    );
    assert!(
        (ffloat(&s, "MouseX") - 320.0).abs() < 1e-3,
        "mouse x forwarded"
    );
    assert!(
        (ffloat(&s, "MouseY") - 240.0).abs() < 1e-3,
        "mouse y forwarded"
    );
    backend.step(1).unwrap();
    let s = backend.snapshot().unwrap();
    assert!(
        !fbool(&s, "MouseLeftStarted"),
        "fast pointer click does not repeat its down edge"
    );
    assert!(
        !fbool(&s, "MouseLeftCanceled"),
        "fast pointer click does not repeat its release"
    );
    assert!(
        !fbool(&s, "MouseLeftHeld"),
        "fast pointer click stays released"
    );

    let s = drive_pointer(&mut backend, 100.0, 50.0, &[]);
    assert!(
        (ffloat(&s, "MouseX") - 100.0).abs() < 1e-3,
        "pointer move x forwarded without buttons"
    );
    assert!(
        (ffloat(&s, "MouseY") - 50.0).abs() < 1e-3,
        "pointer move y forwarded without buttons"
    );

    let before_reload = drive(&mut backend, &[]);
    let reloaded = backend.reload_scripts(&project).unwrap();
    assert_eq!(reloaded.mode, acacia_editor_play::ScriptReloadMode::Full);
    assert!(
        backend.scripts_loaded(),
        "the reloaded script stays attached"
    );
    let s = backend.snapshot().unwrap();
    assert_eq!(ffloat(&s, "X"), ffloat(&before_reload, "X"));
    assert_eq!(fstr(&s, "Text"), fstr(&before_reload, "Text"));
    assert_eq!(
        fint(&s, "SpacePresses"),
        fint(&before_reload, "SpacePresses")
    );

    let s = drive(&mut backend, &["ArrowRight"]);
    assert!(
        fbool(&s, "RightHeld"),
        "the reloaded script reads held input"
    );
    assert!((ffloat(&s, "X") - ffloat(&before_reload, "X") - 1.0).abs() < 1e-3);
    let s = drive(&mut backend, &[]);
    assert!(
        !fbool(&s, "RightHeld"),
        "release reaches the reloaded script"
    );
    let s = drive(&mut backend, &["Space"]);
    assert_eq!(
        fint(&s, "SpacePresses"),
        fint(&before_reload, "SpacePresses") + 1
    );
    let s = drive_text(&mut backend, "Reloaded");
    assert_eq!(fstr(&s, "Text"), "HeroReloaded");
    assert_eq!(
        fint(&s, "TextEvents"),
        fint(&before_reload, "TextEvents") + 1
    );
    let s = drive_pointer(&mut backend, 80.0, 40.0, &["LeftButton"]);
    assert!(fbool(&s, "MouseLeftStarted"));
    assert!(fbool(&s, "MouseLeftHeld"));
    let s = drive_pointer(&mut backend, 80.0, 40.0, &[]);
    assert!(fbool(&s, "MouseLeftCanceled"));
    assert!(!fbool(&s, "MouseLeftHeld"));

    backend.exit().unwrap();

    let _ = std::fs::remove_dir_all(&project);
}
