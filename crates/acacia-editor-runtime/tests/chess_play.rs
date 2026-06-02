//! End-to-end full-rules chess in headless play mode, driven by the agent
//! command channel (the editor `SendCommand` route -> a live script field) and
//! verified by reading the board back from snapshots. This exercises the whole
//! agent loop a human-less editor needs: build -> play -> inject move -> step ->
//! read state, plus rejection of illegal moves and the special-move rules
//! (castling, en passant, promotion) and checkmate detection.
//!
//! Requires the dotnet toolchain and a built `Acacia.Engine` (set
//! `ACACIA_ENGINE_DIR`, or build `dotnet/Acacia/Engine`). The CoreCLR runtime is
//! process-global, so this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! ACACIA_ENGINE_DIR=$PWD/dotnet/Acacia/Engine/bin/Debug/net10.0 \
//!   cargo test -p acacia-editor-runtime --test chess_play -- --ignored --test-threads=1
//! ```
//!
//! The crate's `build.rs` exports the `acacia_*` FFI symbols into this test
//! binary's dynamic symbol table so managed `[DllImport("acacia_ffi")]` resolves.

use std::path::{Path, PathBuf};

use acacia_editor::host::{EditorHost, EditorHostRequest};
use acacia_editor::play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioCore"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c5"
name = "ChessGame"
order = 0

[node.scripts.ChessGame]
Command = ""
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

/// Read a public string field of the ChessGame script back from a snapshot.
fn field(scene: &NodeFile, name: &str) -> String {
    scene.nodes[0]
        .scripts
        .get("ChessGame")
        .and_then(|value| value.get(name))
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Inject a command, advance one frame, and read `(Board, Status)` back — the
/// exact loop an agent runs over the editor host.
fn play(backend: &mut RuntimePlayBackend, cmd: &str) -> (String, String) {
    backend.send_command("ChessGame", "Command", cmd).unwrap();
    backend.step(1).unwrap();
    let scene = backend.snapshot().unwrap();
    (field(&scene, "Board"), field(&scene, "Status"))
}

/// The piece-placement field of a FEN, split into ranks 8..1.
fn ranks(board: &str) -> Vec<String> {
    board
        .split(' ')
        .next()
        .unwrap()
        .split('/')
        .map(str::to_string)
        .collect()
}

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn chess_full_rules_via_command_channel() {
    let Some(engine) = engine_dir() else {
        eprintln!("skip: Acacia.Engine not built and ACACIA_ENGINE_DIR unset");
        return;
    };
    std::env::set_var("ACACIA_ENGINE_DIR", &engine);

    // Stage a buildable project from the audio-core sample, then drop in the
    // chess engine script and a single-node scene that carries it.
    let project = std::env::temp_dir().join(format!("acacia-chess-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/audio-core");
    copy_dir_all(&sample, &project);
    let _ = std::fs::remove_dir_all(project.join("obj"));
    std::fs::create_dir_all(project.join("assets/scripts")).unwrap();
    std::fs::write(
        project.join("assets/scripts/ChessGame.cs"),
        include_str!("fixtures/ChessGame.cs"),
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

    // First frame runs Start(), which sets up the opening position.
    backend.step(1).unwrap();
    let opening = backend.snapshot().unwrap();
    assert_eq!(field(&opening, "Board"), START_FEN, "opening position");

    // 1) An illegal move is rejected and the board is left untouched.
    let (board, status) = play(&mut backend, "e2e5");
    assert_eq!(status, "illegal:e2e5", "illegal move should be rejected");
    assert_eq!(board, START_FEN, "board unchanged after illegal move");

    // 2) Fool's mate: black checkmates white in two moves.
    play(&mut backend, "reset");
    play(&mut backend, "f2f3");
    play(&mut backend, "e7e5");
    play(&mut backend, "g2g4");
    let (_, status) = play(&mut backend, "d8h4");
    assert_eq!(status, "checkmate:black_wins", "Fool's mate");

    // 3) Castling (white short): king e1->g1, rook h1->f1.
    play(&mut backend, "reset");
    for mv in ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"] {
        let (_, status) = play(&mut backend, mv);
        assert!(!status.starts_with("illegal"), "{mv} rejected: {status}");
    }
    let (board, status) = play(&mut backend, "e1g1");
    assert!(!status.starts_with("illegal"), "O-O rejected: {status}");
    assert_eq!(ranks(&board)[7], "RNBQ1RK1", "after O-O, rank 1: {board}");

    // 4) En passant: white pawn captures on d6, removing the d5 pawn.
    play(&mut backend, "reset");
    for mv in ["e2e4", "a7a6", "e4e5", "d7d5"] {
        let (_, status) = play(&mut backend, mv);
        assert!(!status.starts_with("illegal"), "{mv} rejected: {status}");
    }
    let (board, status) = play(&mut backend, "e5d6");
    assert!(
        !status.starts_with("illegal"),
        "en passant rejected: {status}"
    );
    assert_eq!(ranks(&board)[2], "p2P4", "after e.p., rank 6: {board}");

    // 5) Promotion: a white pawn promotes to a queen by capturing on c8.
    play(&mut backend, "reset");
    for mv in [
        "a2a4", "h7h6", "a4a5", "h6h5", "a5a6", "h5h4", "a6b7", "g8f6",
    ] {
        let (_, status) = play(&mut backend, mv);
        assert!(!status.starts_with("illegal"), "{mv} rejected: {status}");
    }
    let (board, status) = play(&mut backend, "b7c8q");
    assert!(
        !status.starts_with("illegal"),
        "promotion rejected: {status}"
    );
    assert!(
        ranks(&board)[0].contains('Q'),
        "promoted queen on rank 8: {board}"
    );

    let _ = std::fs::remove_dir_all(&project);
}
