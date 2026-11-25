use super::*;
use crate::session_thread::SessionThread;

#[test]
fn code_hooks_on_load_reload_and_shutdown_can_call_the_live_editor() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    let marker = project.path().join("lifecycle.txt");
    let marker_literal = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let assembly = build_fixture_assembly(
        &dotnet,
        project.path(),
        &format!(
            r#"
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
public static class LiveLifecycleHooks {{
    [OnCodeInitializing]
    private static void Initialize() {{
        EditorConsole.Clear();
        System.IO.File.AppendAllText({marker_literal}, "enable\n");
    }}
    [OnCodeDeinitializing]
    private static void Deinitialize() {{
        EditorConsole.Clear();
        System.IO.File.AppendAllText({marker_literal}, "disable\n");
    }}
}}
"#
        ),
    );
    write(
        &project.path().join("acacia.toml"),
        "[project]\nname = \"live-lifecycle\"\n[engine.packages]\nenabled = []\n",
    );
    let sources = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&sources).unwrap();
    write(&sources.join("fixture.csproj"), &fixture_project(&dotnet));
    let built = project.path().join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&built).unwrap();
    let published = built.join(format!("{FIXTURE_ASSEMBLY}.dll"));
    std::fs::copy(&assembly, &published).unwrap();
    let assembly_list = acacia_paths::project_cache_dir(project.path())
        .join("script-metadata/editor-assemblies.txt");
    std::fs::create_dir_all(assembly_list.parent().unwrap()).unwrap();
    write(&assembly_list, &format!("{}\n", published.display()));
    let project_path = project.path().to_path_buf();
    let thread = SessionThread::spawn_services(move || {
        let prepared = crate::startup::prepare_editor(&project_path, true, None)
            .map_err(|error| error.to_string())?;
        // Preparation must not run editor code before the services exist.
        assert!(!project_path.join("lifecycle.txt").exists());
        std::rc::Rc::try_unwrap(crate::editor_services::fixture::services_for_session(
            prepared.session,
        ))
        .map_err(|_| "unexpected fixture service owner".into())
    })
    .unwrap();
    let handle = thread.handle();
    handle
        .with_services(|services| services.initialize_extensions(true))
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "enable\n");
    handle
        .with_services(move |services| services.reload_extensions(Some(&published)))
        .unwrap()
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "enable\ndisable\nenable\n"
    );
    thread.stop().unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "enable\ndisable\nenable\ndisable\n"
    );
}
