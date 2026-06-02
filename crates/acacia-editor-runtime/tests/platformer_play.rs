//! End-to-end 3D cube platformer in headless play mode, driven by the agent
//! input channel (the editor `SendInput` route -> a virtual keyboard feeding raw
//! device state) and verified by reading the player state back from snapshots.
//! This exercises the whole agent loop a human-less editor needs for a *real,
//! input-driven* game: build -> play -> inject keys -> step -> read state, with
//! gravity, AABB collision/landing, jumping, falling + respawn, and reaching a
//! goal — all without a window or a physical keyboard.
//!
//! Requires the dotnet toolchain and a built `Acacia.Engine` (set
//! `ACACIA_ENGINE_DIR`, or build `dotnet/Acacia/Engine`). The CoreCLR runtime is
//! process-global, so this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! ACACIA_ENGINE_DIR=$PWD/dotnet/Acacia/Engine/bin/Debug/net10.0 \
//!   cargo test -p acacia-editor-runtime --test platformer_play -- --ignored --test-threads=1
//! ```
//!
//! The crate's `build.rs` exports the `acacia_*` FFI symbols into this test
//! binary's dynamic symbol table so managed `[DllImport("acacia_ffi")]` resolves.

use std::path::{Path, PathBuf};

use acacia_editor::host::{EditorHost, EditorHostRequest};
use acacia_editor::play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

// Logic-only scene: a single node carrying the platformer script. The level
// geometry lives inside the script (its collision source of truth), so the test
// needs no meshes or camera — it reads player state straight from snapshots.
const SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioCore"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c7"
name = "Player"
order = 0

[node.scripts.CubePlatformer]
Status = "playing"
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

/// A public field of the CubePlatformer script, read back from a snapshot.
fn sfield<'a>(scene: &'a NodeFile, name: &str) -> Option<&'a toml::Value> {
    scene.nodes[0]
        .scripts
        .get("CubePlatformer")
        .and_then(|value| value.get(name))
}

fn fstr(scene: &NodeFile, name: &str) -> String {
    sfield(scene, name)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string()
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

/// Hold `keys` for one tick and advance one frame — the unit of the agent loop.
fn drive(backend: &mut RuntimePlayBackend, keys: &[&str]) {
    let owned: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    backend.send_input(&owned).unwrap();
    backend.step(1).unwrap();
}

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn platformer_full_loop_via_input_channel() {
    let Some(engine) = engine_dir() else {
        eprintln!("skip: Acacia.Engine not built and ACACIA_ENGINE_DIR unset");
        return;
    };
    std::env::set_var("ACACIA_ENGINE_DIR", &engine);

    // Stage a buildable project from the audio-core sample, then drop in the
    // platformer script and a single-node scene that carries it.
    let project = std::env::temp_dir().join(format!("acacia-platformer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/audio-core");
    copy_dir_all(&sample, &project);
    let _ = std::fs::remove_dir_all(project.join("obj"));
    std::fs::create_dir_all(project.join("assets/scripts")).unwrap();
    std::fs::write(
        project.join("assets/scripts/CubePlatformer.cs"),
        include_str!("fixtures/CubePlatformer.cs"),
    )
    .unwrap();
    std::fs::write(project.join("Scenes/AudioCore.scene.toml"), SCENE).unwrap();

    // Open + build the project's C# via the editor host.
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
        eprintln!("skip: dotnet build unavailable: {built:?}");
        let _ = std::fs::remove_dir_all(&project);
        return;
    }

    // Enter play on the live authoring scene.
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

    // 1) Gravity + landing: with no input, the player drops from the start pose
    //    and comes to rest on the ground platform (top at y=0.25, so the 1x1
    //    cube's center settles at y=0.75).
    for _ in 0..40 {
        drive(&mut backend, &[]);
    }
    let rest = backend.snapshot().unwrap();
    assert_eq!(fstr(&rest, "Status"), "playing");
    assert_eq!(fint(&rest, "FallCount"), 0, "no fall yet");
    assert!(
        fbool(&rest, "Grounded"),
        "player should be grounded after falling onto the ground"
    );
    assert!(
        (ffloat(&rest, "PlayerY") - 0.75).abs() < 0.05,
        "player should rest on the ground at y~0.75, got {}",
        ffloat(&rest, "PlayerY")
    );

    // 2) Falling off the world: walk left off the ground's left edge; the player
    //    drops below the fall limit, increments FallCount, and respawns at start.
    let falls_before = fint(&rest, "FallCount");
    let mut fell = false;
    for _ in 0..300 {
        drive(&mut backend, &["ArrowLeft"]);
        if fint(&backend.snapshot().unwrap(), "FallCount") > falls_before {
            fell = true;
            break;
        }
    }
    assert!(
        fell,
        "walking off the left edge should make the player fall and respawn"
    );
    // Let it settle after the respawn, then confirm it is back near the start.
    for _ in 0..60 {
        drive(&mut backend, &[]);
    }
    let respawned = backend.snapshot().unwrap();
    assert!(
        fbool(&respawned, "Grounded"),
        "after respawn the player should settle on the ground"
    );
    assert!(
        (ffloat(&respawned, "PlayerX") - (-4.0)).abs() < 1.5,
        "respawn should be near the start x=-4, got {}",
        ffloat(&respawned, "PlayerX")
    );

    // 3) Reaching the goal: a simple policy — always move right, and jump
    //    whenever grounded — climbs the staircase to the goal. Pressing Space
    //    only on alternating grounded ticks gives the script a fresh edge each
    //    jump (it self-gates against multi-jump).
    let mut held_space = false;
    let mut won = false;
    let mut last_x = ffloat(&respawned, "PlayerX");
    for _ in 0..1500 {
        let snap = backend.snapshot().unwrap();
        last_x = ffloat(&snap, "PlayerX");
        if fstr(&snap, "Status") == "won" {
            won = true;
            break;
        }
        let mut keys: Vec<&str> = vec!["ArrowRight"];
        if fbool(&snap, "Grounded") && !held_space {
            keys.push("Space");
            held_space = true;
        } else {
            held_space = false;
        }
        drive(&mut backend, &keys);
    }
    assert!(
        won,
        "player should reach the goal by moving right and jumping; last x = {last_x}"
    );
    let win = backend.snapshot().unwrap();
    assert_eq!(fstr(&win, "Status"), "won");
    assert!(
        ffloat(&win, "PlayerX") >= 6.5,
        "winning means reaching the goal platform on the right, x = {}",
        ffloat(&win, "PlayerX")
    );
    assert!(
        fint(&win, "JumpCount") >= 3,
        "climbing the staircase needs several jumps, got {}",
        fint(&win, "JumpCount")
    );

    let _ = std::fs::remove_dir_all(&project);
}
