use std::{cell::Cell, collections::BTreeSet, path::PathBuf, rc::Rc};

use acacia_editor_protocol::EditorHostError;
use acacia_editor_rs::{
    CodeLoadReason, CodeUnloadReason, LinkedEditorError, LinkedEditors, PackageAssetError, native::HostRequest,
};
use serde_json::Value;

use super::declaration_differential::{MANAGED_TEST_LOCK, dotnet_build, managed_editor_dir, write};
use super::*;
use crate::test_support::managed_editor::build_fixture_assembly;

/// A linked editor implementation that appends its start/stop events to the
/// same marker file the C# fixture assembly logs to, so one file records the
/// combined cross-provider lifecycle order.
struct MarkerLinked {
    marker: PathBuf,
    running: Cell<bool>,
    command_id: String,
}

impl MarkerLinked {
    fn log(&self, line: &str) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.marker)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    }
}

impl LinkedEditors for MarkerLinked {
    fn plugins(&self) -> BTreeSet<&'static str> {
        BTreeSet::from(["marker"])
    }

    fn declarations(&self, plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError> {
        if plugins.is_empty() {
            return Ok(serde_json::json!({}));
        }
        Ok(serde_json::json!({
            "commands": [{
                "id": self.command_id,
                "displayName": "Marker Linked",
                "category": "Fixture",
                "description": ""
            }]
        }))
    }

    fn initialize(
        &self,
        _plugins: &BTreeSet<String>,
        _project: Option<&std::path::Path>,
        _state: &Value,
        reason: CodeLoadReason,
        _host: Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>>,
    ) -> Result<Value, LinkedEditorError> {
        self.running.set(true);
        self.log(&format!("linked:init:{reason:?}"));
        Ok(serde_json::json!([]))
    }

    fn is_running(&self) -> bool {
        self.running.get()
    }

    fn call(&self, operation: &str, _arguments: &Value) -> Result<Value, LinkedEditorError> {
        if operation == "windowCapture" {
            return Ok(serde_json::json!({ "failures": [] }));
        }
        if operation == "disabledCommands" {
            return Ok(serde_json::json!({ "disabled": [], "failures": [] }));
        }
        Ok(serde_json::json!([]))
    }

    fn package_asset(&self, _plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError> {
        Err(PackageAssetError::NotEmbedded { uri: uri.to_owned() })
    }

    fn shutdown(&self, reason: CodeUnloadReason) -> Value {
        self.running.set(false);
        self.log(&format!("linked:shutdown:{reason:?}"));
        serde_json::json!([])
    }
}

fn csharp_order_source(marker: &std::path::Path, generation: &str, extra_command: Option<&str>) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let command = match extra_command {
        Some(path) => format!(
            r#"
    [MenuItem("{path}")]
    public static void Conflict() {{ }}
"#
        ),
        None => String::new(),
    };
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class ProviderOrderHooks
{{
    private static void Log(string message) =>
        System.IO.File.AppendAllText({marker}, "cs:{generation}:" + message + "\n");

    [OnCodeLoaded]
    private static void Loaded(CodeLoadReason reason) => Log("loaded:" + reason);

    [OnCodeInitializing]
    private static void Initializing(CodeLoadReason reason) => Log("init:" + reason);

    [OnCodeDeinitializing]
    private static void Deinitializing(CodeUnloadReason reason) => Log("deinit:" + reason);

    [OnCodeUnloading]
    private static void Unloading(CodeUnloadReason reason) => Log("unload:" + reason);
    {command}
}}
"#
    )
}

fn drain_lines(marker: &std::path::Path) -> Vec<String> {
    let content = std::fs::read_to_string(marker).unwrap_or_default();
    write(marker, "");
    content.lines().map(str::to_owned).collect()
}

#[test]
fn coreclr_and_linked_providers_follow_one_start_order_and_exact_reverse_stop_order() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = shutdown_startup_session();

    let project = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir().unwrap();
    let marker = project.path().join("provider-order.txt");
    std::fs::write(
        project.path().join("provider-order.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    let linked = Rc::new(MarkerLinked {
        marker: marker.clone(),
        running: Cell::new(false),
        command_id: "menu:Fixture/Collision".into(),
    });
    let linked_decls = LinkedDeclarations::of(linked.as_ref(), BTreeSet::from(["marker".to_owned()])).unwrap();

    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("provider-order", project.path().display().to_string(), "ready");
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        crate::editor_services::EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: Rc::new(std::cell::RefCell::new(
                acacia_editor::session::EditorSession::from_state(state),
            )),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap()
        .with_linked_editors(linked.clone()),
    );

    // 1. Initial load: start order is [CoreClr, Linked].
    let assembly = build_fixture_assembly(&dotnet, build.path(), &csharp_order_source(&marker, "first", None));
    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| {
            Ok(linked_decls.clone())
        })
        .unwrap();
    assert_eq!(
        drain_lines(&marker),
        [
            "cs:first:loaded:Initial",
            "cs:first:init:Initial",
            "linked:init:Initial"
        ],
        "initial start order must be CoreClr then Linked"
    );

    // 2. Reload: stop order must be exact reverse [Linked, CoreClr], then start [CoreClr, Linked].
    write(
        &build.path().join("FixturePlugin.cs"),
        &csharp_order_source(&marker, "second", None),
    );
    dotnet_build(&build.path().join("fixture.csproj"), build.path(), &[]);
    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| {
            Ok(linked_decls.clone())
        })
        .unwrap();
    assert_eq!(
        drain_lines(&marker),
        [
            "linked:shutdown:Reload",
            "cs:first:deinit:Reload",
            "cs:first:unload:Reload",
            "cs:second:loaded:Reload",
            "cs:second:init:Reload",
            "linked:init:Reload",
        ],
        "reload must stop providers in exact reverse of start order (Linked then CoreClr) \
         before starting CoreClr then Linked"
    );

    // 3. Candidate validation failure must stop neither Linked nor CoreClr.
    write(
        &build.path().join("FixturePlugin.cs"),
        &csharp_order_source(&marker, "conflict", Some("Fixture/Collision")),
    );
    dotnet_build(&build.path().join("fixture.csproj"), build.path(), &[]);
    let conflict = services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| {
            Ok(linked_decls.clone())
        })
        .unwrap_err();
    assert!(conflict.to_string().contains("menu:Fixture/Collision"), "{conflict}");
    assert!(
        drain_lines(&marker).is_empty(),
        "failed candidate validation must not stop either provider"
    );

    // 4. Post-stop failure falls back after stopping in [Linked, CoreClr] order,
    //    and recovery restarts in [CoreClr, Linked] with Reload.
    struct FailAfterStop;
    impl DeclarationProducer for FailAfterStop {
        fn reload_declarations(
            &self,
            request: DeclarationLoadRequest<'_>,
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
            _after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            CoreClrDeclarationProducer.reload_declarations(request, validate, before_stop, &|| {
                Err(ManagedEditorLoadError::Project("simulated post-stop failure".into()))
            })
        }
    }
    write(
        &build.path().join("FixturePlugin.cs"),
        &csharp_order_source(&marker, "second", None),
    );
    dotnet_build(&build.path().join("fixture.csproj"), build.path(), &[]);
    let err = services
        .reload_extensions_with(Some(&assembly), &FailAfterStop, &|| Ok(linked_decls.clone()))
        .unwrap_err();
    assert!(err.to_string().contains("simulated post-stop failure"), "{err}");
    assert_eq!(
        drain_lines(&marker),
        [
            "linked:shutdown:Reload",
            "cs:second:deinit:Reload",
            "cs:second:unload:Reload",
        ],
        "post-stop fallback must stop providers in exact reverse order (Linked then CoreClr)"
    );
    assert!(services.rust_providers().is_empty());

    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| {
            Ok(linked_decls.clone())
        })
        .unwrap();
    assert_eq!(
        drain_lines(&marker),
        ["cs:second:loaded:Reload", "cs:second:init:Reload", "linked:init:Reload"],
        "recovery after fallback must start CoreClr then Linked with Reload"
    );

    // 5. Shutdown: exact same reverse stop order [Linked, CoreClr].
    services.shutdown_with_host();
    assert_eq!(
        drain_lines(&marker),
        [
            "linked:shutdown:Shutdown",
            "cs:second:deinit:Shutdown",
            "cs:second:unload:Shutdown",
        ],
        "shutdown must stop providers in exact reverse of start order (Linked then CoreClr)"
    );
}
