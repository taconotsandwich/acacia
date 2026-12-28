//! End-to-end C# script execution in headless editor play mode.
//!
//! Requires the dotnet toolchain. The CoreCLR runtime is process-global, so
//! this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! cargo test -p acacia-editor-runtime --test scripted_play -- --ignored --test-threads=1
//! ```
//!
//! Leave `ACACIA_ENGINE_DIR` unset and the editor builds the checkout's
//! engine, source generator and weaver. Set, it is the only source of them,
//! so it names a folder that holds the engine and the weaver: the managed
//! folder of a headed bundle `just bundle build` staged,
//! `target/dev-bundle/acacia-<platform>/lib/dotnet`
//! (`target/dev-app.noindex/acacia.app/Contents/lib/dotnet` on macOS).
//!
//! The crate's `build.rs` exports the `acacia_*` FFI symbols into this test
//! binary's dynamic symbol table so managed `[DllImport("acacia_ffi")]` resolves.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayLogLevel, PlayModeBackend, PlaySessionStart};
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
    let path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&dst)).unwrap();
    let mut manifest: toml::Value = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    manifest["engine"]["packages"]["enabled"] =
        toml::Value::Array(vec![toml::Value::String("acacia-script-cs".into())]);
    std::fs::write(path, toml::to_string_pretty(&manifest).unwrap()).unwrap();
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

/// Collects the message of every log event of the thread it is the default
/// subscriber of.
#[derive(Clone, Default)]
struct LogLines(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for LogLines {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message<'a>(&'a mut Vec<String>);
        impl tracing::field::Visit for Message<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0.push(format!("{value:?}"));
                }
            }
        }
        event.record(&mut Message(&mut self.0.lock().unwrap()));
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

#[test]
#[ignore = "requires dotnet; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn coreclr_script_executes_and_mutates_transform() {
    initialize_editor_registry();
    if let Some(problem) = engine_dir_problem() {
        skip_or_fail(problem);
        return;
    }

    // Stage a buildable project, add a deterministic progress script, and
    // point a node at it.
    let project = std::env::temp_dir().join(format!("acacia-rt-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    copy_scaffold_project(&project);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();

    std::fs::write(
        project.join("assets/scripts/csharp/ProgressCounter.cs"),
        r#"using System.Globalization;
using Acacia.Engine;

public sealed class StepData : AcaciaDataAsset
{
    public float Step;
}

public sealed partial class ProgressCounter : AcaciaScript, IAwake, IUpdate
{
    public AssetRef<StepData> Data;
    private float StepX;
    private float Progress;
    public void Awake()
    {
        using var data = Assets.Load(Assets.Resolve<StepData>("project://assets/step.acaciadata"));
        StepX = data.Asset.Step;
    }
    public void Update()
    {
        Progress += StepX;
        Node.Name = Progress.ToString(CultureInfo.InvariantCulture);
        Debug.LogError($"ProgressCounter x={Progress}", "ProgressCounter");
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        project.join("assets/step.acaciadata"),
        "type = \"StepData\"\nstep = 0.5\n",
    )
    .unwrap();
    std::fs::write(
        project.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "ScriptedPlay"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Mover"
dimension = "general"
order = 0

[node.scripts.ProgressCounter]
"#
        ),
    )
    .unwrap();

    // Build the project's C#.
    let mut session = EditorSession::new();
    session.replace_project(&project).expect("open the project");
    let built = session.build_scripts();
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }
    let (imported, step_data) = session.import_assets(&["assets/step.acaciadata".to_string()], false);
    assert_eq!(
        imported.status,
        acacia_editor::session::EditorCommandStatus::Succeeded,
        "import Play data: {imported:?}"
    );

    // Drive the real play backend on the live authoring world.
    let mut world = session.to_node_file().unwrap();
    world.nodes[0].scripts.insert(
        "ProgressCounter".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from([(
            "Data".to_string(),
            acacia_binary::Value::String(step_data.unwrap()[0].to_string()),
        )])),
    );
    let mut backend = RuntimePlayBackend::new(&[]);
    let lines = LogLines::default();
    let enter = acacia_tracing_test_support::with_subscriber(lines.clone(), || {
        backend.enter(PlaySessionStart::new(&world, &project))
    })
    .unwrap();
    // The scripts load before the world, so the load knows the script the node
    // names and the data asset type the script refers to.
    let lines = lines.0.lock().unwrap().clone();
    assert!(!lines.is_empty(), "entering Play logs through the subscriber");
    for unknown in ["no selected script host owns", "no loader registered"] {
        assert!(!lines.iter().any(|line| line.contains(unknown)), "{lines:#?}");
    }
    assert!(
        enter.logs.iter().any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load: {:?}",
        enter.logs
    );

    let step = backend.step(10).unwrap();
    let progress_after_ten_steps = backend.snapshot().unwrap();
    assert_eq!(
        progress_after_ten_steps.nodes[0].name.as_ref(),
        "5",
        "C# Update should set core progress to exact 10*0.5=5",
    );

    // The script's Debug.LogError was captured into the console stream.
    let captured: Vec<_> = enter
        .logs
        .iter()
        .chain(step.logs.iter())
        .filter(|l| l.message.contains("ProgressCounter x="))
        .collect();
    assert!(!captured.is_empty(), "expected captured C# logs, got: {:?}", step.logs);
    assert_eq!(captured[0].level, PlayLogLevel::Error);

    backend.exit().unwrap();
    assert!(!backend.is_active());

    let second_enter = backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert!(
        second_enter
            .logs
            .iter()
            .any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load on second play: {:?}",
        second_enter.logs
    );
    let second_step = backend.step(4).unwrap();
    let second_progress = backend.snapshot().unwrap();
    assert_eq!(
        second_progress.nodes[0].name.as_ref(),
        "2",
        "second play should start from the authoring world and set core progress to exact 4*0.5=2",
    );
    assert!(
        second_enter
            .logs
            .iter()
            .chain(second_step.logs.iter())
            .any(|l| l.message.contains("ProgressCounter x=")),
        "expected captured C# logs after second play, got: {:?}",
        second_step.logs
    );

    backend.exit().unwrap();
    let _ = std::fs::remove_dir_all(&project);
}
