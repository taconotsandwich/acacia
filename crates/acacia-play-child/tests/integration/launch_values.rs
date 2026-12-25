//! What a real child does with the launch values of its game, and what it
//! writes to its stderr: the scripts of a project's own Play image, and the
//! child the editor ships.

use acacia_editor_play::{
    PlayChild, PlayLaunchValue, PlayLog, PlayLogLevel, PlayModeBackend, PlaySessionStart, PlayStepResult,
};

/// A Rust script that publishes the value it was given and writes a line to
/// stdout and to stderr as it starts.
pub(crate) const RUST_PROBE: &str = r#"
#[script]
#[derive(Clone, Default)]
pub struct LaunchProbe;
impl acacia::script::Start for LaunchProbe {
    fn start(&mut self, cx: &mut ScriptCtx) {
        let mut values = cx.resource_mut::<acacia::app::LaunchValues>().unwrap();
        let given = values.get("net.connect").unwrap_or("none").to_owned();
        values.publish("rust.read", given).unwrap();
        println!("a Rust line on stdout");
        eprintln!("a Rust line on stderr");
    }
}
"#;

/// The C# script that does the same, and logs a warning, which the child
/// sends as a log of the game and also writes to its stderr.
pub(crate) const MANAGED_PROBE: &str = r#"
using Acacia.Engine;
public sealed partial class ManagedLaunchProbe : AcaciaScript3D, IStart {
    public void Start() {
        LaunchValues.Publish("csharp.read", LaunchValues.TryGet("net.connect", out string given) ? given : "none");
        Debug.LogWarning("a C# warning");
        System.Console.WriteLine("a C# line on stdout");
        System.Console.Error.WriteLine("a C# line on stderr");
    }
}
"#;

/// Add what `next` brought to `said`.
pub(crate) fn add(said: &mut PlayStepResult, mut next: PlayStepResult) {
    said.logs.append(&mut next.logs);
    said.published_values.append(&mut next.published_values);
}

/// Each probe published what it read once, and the C# warning is one log.
pub(crate) fn assert_both_probes_read(said: &PlayStepResult, value: &str) {
    let mut read: Vec<_> = said
        .published_values
        .iter()
        .map(|published| (published.key.as_str(), published.value.as_str()))
        .collect();
    read.sort_unstable();
    assert_eq!(read, [("csharp.read", value), ("rust.read", value)]);
    let warnings = said.logs.iter().filter(|log| log.message.contains("a C# warning"));
    assert_eq!(warnings.count(), 1, "{:?}", said.logs);
}

/// The lines of both children, without the warnings they sent as logs. A line a
/// script writes to stdout is one of stderr: only answers go to stdout. The Rust
/// probe starts once in each child. The C# one starts once more, in the first
/// child, where a reload of the C# scripts alone starts them over with the code
/// that was built in between.
pub(crate) fn assert_stderr_has_each_line_once(logs: &[PlayLog]) {
    let count = |line: &str| logs.iter().filter(|log| log.message == line).count();
    for stream in ["stdout", "stderr"] {
        assert_eq!(count(&format!("a Rust line on {stream}")), 1, "{logs:?}");
        assert_eq!(count(&format!("a rebuilt Rust line on {stream}")), 1, "{logs:?}");
        assert_eq!(count(&format!("a C# line on {stream}")), 1, "{logs:?}");
        assert_eq!(count(&format!("a rebuilt C# line on {stream}")), 2, "{logs:?}");
    }
    assert!(!logs.iter().any(|log| log.message.contains("a C# warning")), "{logs:?}");
}

/// A project without packages that holds a settings file no package provides,
/// which the child warns of.
fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"launch-values-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let settings = project.path().join("settings/project");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("unknown_provider.acaciadata"), "value = 1\n").unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();
    project
}

#[test]
fn the_shipped_child_refuses_an_invalid_key_and_its_warning_is_a_line_of_stderr() {
    crate::initialize_editor_registry();
    let project = project();
    let root = project.path().canonicalize().unwrap();
    let world = acacia_editor_play::backend_contract::minimal_world();
    let mut backend = PlayChild::new();

    let error = backend
        .enter(PlaySessionStart {
            launch_values: &[PlayLaunchValue::new("NOT A KEY", "s3cret")],
            ..PlaySessionStart::new(&world, &root)
        })
        .unwrap_err()
        .to_string();
    assert!(error.contains("NOT A KEY"), "{error}");
    assert!(!error.contains("s3cret"), "{error}");

    backend.enter(PlaySessionStart::new(&world, &root)).unwrap_err();
    let said = backend.take_stderr_logs();
    let warnings: Vec<_> = said
        .iter()
        .filter(|log| log.message.contains("Cannot load settings 'unknown_provider'"))
        .collect();
    assert_eq!(warnings.len(), 1, "{said:?}");
    assert_eq!(warnings[0].level, PlayLogLevel::Warn);
    assert_eq!(warnings[0].source, "stderr");
}
