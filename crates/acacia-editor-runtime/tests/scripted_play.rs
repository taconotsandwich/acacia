//! End-to-end C# script execution in headless editor play mode.
//!
//! Requires the dotnet toolchain and a built `Acacia.Engine` (set
//! `ACACIA_ENGINE_DIR`, or build `dotnet/Acacia/Engine`). The CoreCLR runtime is
//! process-global, so this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! cargo test -p acacia-editor-runtime --test scripted_play -- --ignored --test-threads=1
//! ```
//!
//! The crate's `build.rs` exports the `acacia_*` FFI symbols into this test
//! binary's dynamic symbol table so managed `[DllImport("acacia_ffi")]` resolves.

use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayLogLevel, PlayModeBackend};
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_runtime::RuntimePlayBackend;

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
    let path = dst.join("acacia.toml");
    let mut manifest: toml::Value =
        toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    manifest["engine"]["packages"]["enabled"] =
        toml::Value::Array(vec![toml::Value::String("acacia-script-cs".into())]);
    std::fs::write(path, toml::to_string_pretty(&manifest).unwrap()).unwrap();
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

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn coreclr_script_executes_and_mutates_transform() {
    // The build finds the engine where engine_dir does: ACACIA_ENGINE_DIR first,
    // then the workspace's Debug output.
    if engine_dir().is_none() {
        skip_or_fail("Acacia.Engine not built and ACACIA_ENGINE_DIR unset".to_string());
        return;
    }

    // Stage a buildable project, add a deterministic mover script, and point a
    // node at it.
    let project = std::env::temp_dir().join(format!("acacia-rt-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    copy_scaffold_project(&project);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();

    std::fs::write(
        project.join("assets/scripts/csharp/TransformMover.cs"),
        r#"using Acacia.Engine;

public sealed class StepData : AcaciaData
{
    public float Step;
}

public sealed partial class TransformMover : AcaciaScript3D, IAwake, IUpdate
{
    private float StepX;
    public void Awake()
    {
        using var data = Assets.Load(Assets.Resolve<StepData>("project://assets/step.acaciadata"));
        StepX = data.Asset.Step;
    }
    public void Update()
    {
        var p = Transform3D.LocalPosition;
        p.X += StepX;
        Transform3D.LocalPosition = p;
        Debug.LogError($"TransformMover x={p.X}", "TransformMover");
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        project.join("assets/step.acaciadata"),
        "type = \"StepData\"\nStep = 0.5\n",
    )
    .unwrap();
    std::fs::write(
        project.join("assets/worlds/main.acacia"),
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "ScriptedPlay"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Mover"
dimension = "3d"
order = 0

[node.scripts.TransformMover]
"#,
    )
    .unwrap();

    // Build the project's C# via the editor host (BuildScripts route).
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
    let imported = session.import_asset("assets/step.acaciadata");
    assert_eq!(
        imported.status,
        acacia_editor::session::EditorCommandStatus::Succeeded,
        "import Play data: {imported:?}"
    );

    // Drive the real play backend on the live authoring world.
    let world = session.to_node_file().unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    let enter = backend.enter(&world, &project).unwrap();
    assert!(
        enter
            .logs
            .iter()
            .any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load: {:?}",
        enter.logs
    );

    let step = backend.step(10).unwrap();
    let moved = backend.snapshot().unwrap();
    let x = moved.nodes[0].transform_3d.as_ref().unwrap().position[0];
    assert!(
        (x - 5.0).abs() < 1e-3,
        "C# Update should move x to 10*0.5=5.0, got {x}"
    );

    // The script's Debug.LogError was captured into the console stream.
    let captured: Vec<_> = enter
        .logs
        .iter()
        .chain(step.logs.iter())
        .filter(|l| l.message.contains("TransformMover x="))
        .collect();
    assert!(
        !captured.is_empty(),
        "expected captured C# logs, got: {:?}",
        step.logs
    );
    assert_eq!(captured[0].level, PlayLogLevel::Error);

    backend.exit().unwrap();
    assert!(!backend.is_active());

    let second_enter = backend.enter(&world, &project).unwrap();
    assert!(
        second_enter
            .logs
            .iter()
            .any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load on second play: {:?}",
        second_enter.logs
    );
    let second_step = backend.step(4).unwrap();
    let second_snapshot = backend.snapshot().unwrap();
    let second_x = second_snapshot.nodes[0]
        .transform_3d
        .as_ref()
        .unwrap()
        .position[0];
    assert!(
        (second_x - 2.0).abs() < 1e-3,
        "second play should start from the authoring world and move x to 4*0.5=2.0, got {second_x}"
    );
    assert!(
        second_enter
            .logs
            .iter()
            .chain(second_step.logs.iter())
            .any(|l| l.message.contains("TransformMover x=")),
        "expected captured C# logs after second play, got: {:?}",
        second_step.logs
    );

    backend.exit().unwrap();
    let _ = std::fs::remove_dir_all(&project);
}
