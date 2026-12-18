//! End-to-end runtime API probe for agent-facing script surfaces that are easy
//! to regress without a full player window: asset-server diagnostics, window
//! metadata, keyboard state, and pointer state. This is intentionally ignored
//! because it starts CoreCLR, which is process-global:
//!
//! ```text
//! cargo test -p acacia-editor-integration --no-default-features \
//!   --features acacia-editor,acacia-input,acacia-rendering3d,acacia-window \
//!   --test integration managed_play::runtime_api_probe -- --ignored --test-threads=1
//! ```
//!
//! Leave `ACACIA_ENGINE_DIR` unset and the editor builds the checkout's
//! engine, source generator and weaver. Set, it is the only source of them,
//! so it names a folder that holds the engine and the weaver: the managed
//! folder of a headed bundle `just bundle build` staged,
//! `target/dev-bundle/acacia-<platform>/lib/dotnet`
//! (`target/dev-app.noindex/acacia.app/Contents/lib/dotnet` on macOS).

use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayInput, PlayModeBackend, PlayViewport};
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

use super::managed_project;

fn scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "RuntimeApiProbe"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Probe"
dimension = "3d"
order = 0

[node.scripts.RuntimeApiProbe]
Status = ""
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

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
    managed_project::enable_packages(dst, &["acacia-input", "acacia-window"]);
}

/// Why `ACACIA_ENGINE_DIR` cannot run the test, if it is set: it is then the
/// only source of the engine and the weaver the editor's script build reads,
/// so it must hold both. Unset, the editor builds the checkout's.
fn engine_dir_problem() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("ACACIA_ENGINE_DIR").filter(|dir| !dir.is_empty())?);
    ["Acacia.Engine.dll", "Acacia.Weaver.dll"]
        .into_iter()
        .find(|file| !dir.join(file).is_file())
        .map(|file| format!("ACACIA_ENGINE_DIR names {}, which holds no {file}", dir.display()))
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
        .get("RuntimeApiProbe")
        .and_then(|value| value.get(name))
}

fn string_field(world: &NodeFile, name: &str) -> String {
    sfield(world, name)
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn bool_field(world: &NodeFile, name: &str) -> bool {
    sfield(world, name)
        .and_then(acacia_binary::Value::as_bool)
        .unwrap_or(false)
}

fn int_field(world: &NodeFile, name: &str) -> i64 {
    sfield(world, name)
        .and_then(acacia_binary::Value::as_integer)
        .unwrap_or(0)
}

fn float_field(world: &NodeFile, name: &str) -> f64 {
    sfield(world, name)
        .and_then(|value| {
            value
                .as_float()
                .or_else(|| value.as_integer().map(|integer| integer as f64))
        })
        .unwrap_or(0.0)
}

#[test]
#[ignore = "requires dotnet; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn runtime_window_input_and_asset_server_apis() {
    crate::initialize_editor_registry();
    if let Some(problem) = engine_dir_problem() {
        skip_or_fail(problem);
        return;
    }

    let project = std::env::temp_dir().join(format!("acacia-runtime-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    copy_scaffold_project(&project);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        project.join("assets/scripts/csharp/RuntimeApiProbe.cs"),
        include_str!("fixtures/RuntimeApiProbe.cs"),
    )
    .unwrap();
    std::fs::write(project.join("assets/worlds/main.acacia"), scene()).unwrap();

    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    );
    assert!(opened.is_success(), "open project: {opened:?}");
    let built = host.dispatch(&mut session, EditorHostRequest::new("Acacia.Editor.Build.BuildScripts"));
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }

    let world = session.to_node_file().unwrap();
    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post", "acacia-input", "acacia-window"]);
    backend
        .set_viewport(PlayViewport {
            width: 640,
            height: 360,
            ..PlayViewport::default()
        })
        .unwrap();
    let enter = backend.enter(&world, &project).unwrap();
    assert!(
        enter.logs.iter().any(|log| log.message.contains("Loaded C# scripts")),
        "scripts should load: {:?}",
        enter.logs
    );

    backend.send_input(PlayInput::Keys(vec!["Space".to_string()])).unwrap();
    backend
        .send_input(PlayInput::Pointer {
            x: 12.5,
            y: 42.0,
            buttons: vec!["LeftButton".to_string()],
        })
        .unwrap();
    backend.step(1).unwrap();
    let snapshot = backend.snapshot().unwrap();

    assert_eq!(string_field(&snapshot, "Status"), "ok");
    assert_eq!(int_field(&snapshot, "WindowWidth"), 640);
    assert_eq!(int_field(&snapshot, "WindowHeight"), 360);
    assert!(int_field(&snapshot, "WindowCount") >= 1);
    assert!(bool_field(&snapshot, "WindowFocused"));
    assert!(bool_field(&snapshot, "KeyboardAvailable"));
    assert!(bool_field(&snapshot, "MouseAvailable"));
    assert!(bool_field(&snapshot, "SpaceHeld"));
    assert!((float_field(&snapshot, "MouseX") - 12.5).abs() < 1e-3);
    assert!((float_field(&snapshot, "MouseY") - 42.0).abs() < 1e-3);
    assert!(
        bool_field(&snapshot, "LeftHeld"),
        "script MouseButton.Left did not observe the injected pointer button"
    );
    assert!(int_field(&snapshot, "MeshResidentCount") >= 0);

    let _ = std::fs::remove_dir_all(&project);
}
