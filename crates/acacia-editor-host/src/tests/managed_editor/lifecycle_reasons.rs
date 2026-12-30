use super::declaration_differential::{MANAGED_TEST_LOCK, dotnet_build, managed_editor_dir, write};
use super::*;
use crate::test_support::managed_editor::build_fixture_assembly;

/// Wraps `CoreClrDeclarationProducer` so `StopStartupSession` runs for real
/// and the replacement then fails before `CommitStartupDeclarations`.
struct FailAfterStopProducer;

impl DeclarationProducer for FailAfterStopProducer {
    fn reload_declarations(
        &self,
        request: DeclarationLoadRequest<'_>,
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
        _after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        CoreClrDeclarationProducer.reload_declarations(request, validate, before_stop, &|| {
            Err(ManagedEditorLoadError::Project("replacement start failed".into()))
        })
    }
}

fn reason_hooks_source(marker: &Path, label: &str) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    format!(
        r#"
using Acacia.Editor;

public static class ReasonHooks
{{
    private static void Log(string message) =>
        System.IO.File.AppendAllText({marker}, "{label}:" + message + "\n");

    [OnCodeLoaded]
    public static void LoadedZero() => Log("loaded0");

    [OnCodeLoaded]
    private static void LoadedReason(CodeLoadReason reason) => Log("loaded:" + reason);

    [OnCodeInitializing]
    private static void InitZero() => Log("init0");

    [OnCodeInitializing]
    public static void InitReason(CodeLoadReason reason) => Log("init:" + reason);

    [OnCodeDeinitializing]
    public static void DeinitZero() => Log("deinit0");

    [OnCodeDeinitializing]
    private static void DeinitReason(CodeUnloadReason reason) => Log("deinit:" + reason);

    [OnCodeUnloading]
    private static void UnloadZero() => Log("unload0");

    [OnCodeUnloading]
    public static void UnloadReason(CodeUnloadReason reason) => Log("unload:" + reason);
}}
"#
    )
}

fn drain(marker: &Path) -> Vec<String> {
    let content = std::fs::read_to_string(marker).unwrap_or_default();
    write(marker, "");
    content.lines().map(str::to_owned).collect()
}

fn project_services(name: &str) -> (tempfile::TempDir, std::rc::Rc<crate::editor_services::EditorServices>) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join(format!("{name}.acaprj")),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project(name, project.path().display().to_string(), "ready");
    let services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state));
    (project, services)
}

#[test]
fn code_load_and_unload_reasons_cover_broken_open_reload_fallback_close_and_switch() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = shutdown_startup_session();

    let (_proj_a, services_a) = project_services("reason-proj-a");
    let build_a = tempfile::tempdir().unwrap();
    let marker = build_a.path().join("reasons.txt");

    // 1. Project A opens without compiled scripts (compile error on open ->
    //    built-in session). When repaired, the project's code loads for the
    //    first time and must receive CodeLoadReason.Initial, not Reload.
    services_a.initialize_extensions(true, &|_| {}).unwrap();
    let assembly_a = build_fixture_assembly(&dotnet, build_a.path(), &reason_hooks_source(&marker, "a1"));
    services_a.reload_extensions(Some(&assembly_a)).unwrap();
    assert_eq!(
        drain(&marker),
        ["a1:loaded:Initial", "a1:loaded0", "a1:init:Initial", "a1:init0"],
        "first load of project code after opening broken on built-in session must be Initial"
    );

    // 2. Subsequent reload of Project A: unloading code receives Reload and
    //    the replacement receives Reload.
    write(
        &build_a.path().join("FixturePlugin.cs"),
        &reason_hooks_source(&marker, "a2"),
    );
    dotnet_build(&build_a.path().join("fixture.csproj"), build_a.path(), &[]);
    services_a.reload_extensions(Some(&assembly_a)).unwrap();
    assert_eq!(
        drain(&marker),
        [
            "a1:deinit:Reload",
            "a1:deinit0",
            "a1:unload:Reload",
            "a1:unload0",
            "a2:loaded:Reload",
            "a2:loaded0",
            "a2:init:Reload",
            "a2:init0",
        ]
    );

    // 3. Working code -> broken reload failing after stop (falls back to
    //    built-in) -> repaired: the unloading code still got Reload even
    //    though the replacement failed to start, and the repaired load is Reload.
    let err = services_a
        .reload_extensions_with(Some(&assembly_a), &FailAfterStopProducer, &|| {
            Ok(LinkedDeclarations::default())
        })
        .unwrap_err();
    assert!(err.to_string().contains("replacement start failed"), "{err}");
    assert_eq!(
        drain(&marker),
        ["a2:deinit:Reload", "a2:deinit0", "a2:unload:Reload", "a2:unload0"],
        "unloading for a replacement that then fails to start must still report Reload"
    );

    write(
        &build_a.path().join("FixturePlugin.cs"),
        &reason_hooks_source(&marker, "a3"),
    );
    dotnet_build(&build_a.path().join("fixture.csproj"), build_a.path(), &[]);
    services_a.reload_extensions(Some(&assembly_a)).unwrap();
    assert_eq!(
        drain(&marker),
        ["a3:loaded:Reload", "a3:loaded0", "a3:init:Reload", "a3:init0"],
        "recovering after a broken reload fallback must report Reload"
    );

    // 4. Closing Project A sends Shutdown and resets the project's initial-load
    //    tracking so reopening Project A starts with Initial again.
    services_a.shutdown_with_host();
    assert_eq!(
        drain(&marker),
        ["a3:deinit:Shutdown", "a3:deinit0", "a3:unload:Shutdown", "a3:unload0"]
    );

    let (_proj_a2, services_a2) = project_services("reason-proj-a2");
    services_a2.reload_extensions(Some(&assembly_a)).unwrap();
    assert_eq!(
        drain(&marker),
        ["a3:loaded:Initial", "a3:loaded0", "a3:init:Initial", "a3:init0"],
        "opening after shutdown must start with Initial"
    );

    // 5. Switching directly to Project B sends Shutdown to Project A and
    //    Initial to Project B.
    let (_proj_b, services_b) = project_services("reason-proj-b");
    let build_b = tempfile::tempdir().unwrap();
    let assembly_b = build_fixture_assembly(&dotnet, build_b.path(), &reason_hooks_source(&marker, "b1"));
    services_b.reload_extensions(Some(&assembly_b)).unwrap();
    assert_eq!(
        drain(&marker),
        [
            "a3:deinit:Shutdown",
            "a3:deinit0",
            "a3:unload:Shutdown",
            "a3:unload0",
            "b1:loaded:Initial",
            "b1:loaded0",
            "b1:init:Initial",
            "b1:init0",
        ],
        "switching projects must send Shutdown to the outgoing project and Initial to the incoming project"
    );

    services_b.shutdown_with_host();
    assert_eq!(
        drain(&marker),
        ["b1:deinit:Shutdown", "b1:deinit0", "b1:unload:Shutdown", "b1:unload0"]
    );
}
