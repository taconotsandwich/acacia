use super::windows::window_services;
use super::*;

#[test]
fn project_scoped_snapshots_survive_switching_with_the_same_assembly() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let marker = first.path().join("value.txt");
    let assembly = persistent_assembly(first.path(), &marker, false);
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let first_state = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, first.path()).unwrap();
    let second_state = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, second.path()).unwrap();
    let services = window_services();
    install_persisted(&services, &assembly, &first_state);
    services.execute_extension_command("menu:Tests/Set First").unwrap();
    install_persisted(&services, &assembly, &second_state);
    services.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "1");
    services.execute_extension_command("menu:Tests/Set Second").unwrap();
    install_persisted(&services, &assembly, &first_state);
    services.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "42");
    services.shutdown_with_host();
    drop(services);
    let restarted = window_services();
    install_persisted(&restarted, &assembly, &second_state);
    restarted.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "7");
    restarted.shutdown_with_host();
    assert!(std::path::Path::new(&first_state.file).is_file());
    assert!(std::path::Path::new(&second_state.file).is_file());
}

#[test]
fn retirement_cleanup_keeps_window_fields_for_reload_and_restart() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = tempfile::tempdir().unwrap();
    let marker = project.path().join("value.txt");
    let assembly = persistent_assembly(project.path(), &marker, true);
    let paths = acacia_paths::AcaciaPaths::from_root(project.path().join("user"));
    let storage = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, project.path()).unwrap();
    let services = window_services();
    install_persisted(&services, &assembly, &storage);
    services.execute_extension_command("menu:Tests/Set First").unwrap();
    install_persisted(&services, &assembly, &storage);
    services.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "42",
        "retirement cleanup is not a user close"
    );
    services.shutdown_with_host();
    drop(services);
    let restarted = window_services();
    install_persisted(&restarted, &assembly, &storage);
    restarted.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "42");
    restarted.shutdown_with_host();
}

fn install_persisted(
    services: &std::rc::Rc<crate::editor_services::EditorServices>,
    assembly: &std::path::Path,
    storage: &crate::managed_editor::EditorWindowStateLocation,
) {
    let _host = services.extension_scope();
    let state = crate::managed_editor::ManagedWindowStateInput::load(storage.clone());
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(assembly), Some(&state), &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
}

fn persistent_assembly(
    directory: &std::path::Path,
    marker: &std::path::Path,
    cleanup_close: bool,
) -> std::path::PathBuf {
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("scoped")]
public sealed class ScopedWindow : EditorWindow {
    public int Value = 1;
    [MenuItem("Tests/Set First")] public static void SetFirst() => EditorWindows.Open<ScopedWindow>().Value = 42;
    [MenuItem("Tests/Set Second")] public static void SetSecond() => EditorWindows.Open<ScopedWindow>().Value = 7;
    [MenuItem("Tests/Read")] public static void Read() => System.IO.File.WriteAllText(MARKER, EditorWindows.Open<ScopedWindow>().Value.ToString());
    CLEANUP
}
"#.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap())
    .replace("CLEANUP", if cleanup_close {
        "[OnCodeDeinitializing] private static void Cleanup() => EditorWindowRegistry.Close(\"scoped\");"
    } else { "" });
    build_fixture_assembly(&managed_editor_dir(), directory, &source)
}

#[test]
fn window_fields_survive_a_full_editor_restart() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("fields.txt");
    let hooks = fixture.path().join("hooks.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
[EditorWindow("persistent")]
public sealed class PersistentWindow : EditorWindow
{
    public int Value = 1;
    [SerializeField] private string label = "initial";
    private static void Hook(string phase, PersistentWindow window) =>
        System.IO.File.AppendAllText(HOOKS, $"{phase}:{window.Value}|{window.label}\n");
    [OnCodeInitializing] private static void Initialize() => Hook("initialize", EditorWindows.Open<PersistentWindow>());
    protected override void OnEnable() => Hook("enable", this);
    [MenuItem("Tests/Set Fields")]
    public static void SetFields()
    {
        var window = EditorWindows.Open<PersistentWindow>();
        window.Value = 42;
        window.label = "changed";
    }
    [MenuItem("Tests/Read Fields")]
    public static void ReadFields()
    {
        var window = EditorWindows.Open<PersistentWindow>();
        System.IO.File.WriteAllText(MARKER, $"{window.Value}|{window.label}");
    }
}
"#
    .replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap())
    .replace("HOOKS", &serde_json::to_string(hooks.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &source);
    let user_paths = acacia_paths::AcaciaPaths::from_root(fixture.path().join("user"));
    let storage = crate::managed_editor::EditorWindowStateLocation::for_project(&user_paths, fixture.path()).unwrap();
    let install = |services: &std::rc::Rc<crate::editor_services::EditorServices>| {
        let state = crate::managed_editor::ManagedWindowStateInput::load(storage.clone());
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), Some(&state), &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    let services = window_services();
    install(&services);
    services.dock().borrow_mut().open_or_select_panel("persistent");
    services.sync_extension_windows();
    services.execute_extension_command("menu:Tests/Set Fields").unwrap();
    services.execute_extension_command("menu:Tests/Read Fields").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "42|changed");

    write(&hooks, "");
    install(&services);
    services.sync_extension_windows();
    services.execute_extension_command("menu:Tests/Read Fields").unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "42|changed",
        "the reload control preserves both fields"
    );
    assert_eq!(
        std::fs::read_to_string(&hooks).unwrap(),
        "initialize:42|changed\nenable:42|changed\n"
    );
    services.shutdown_with_host();
    assert!(std::path::Path::new(&storage.file).is_file());
    drop(services);

    write(&hooks, "");
    let restarted = window_services();
    install(&restarted);
    restarted.dock().borrow_mut().open_or_select_panel("persistent");
    restarted.sync_extension_windows();
    restarted.execute_extension_command("menu:Tests/Read Fields").unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "42|changed",
        "a fresh startup preserves the fields too"
    );
    assert_eq!(
        std::fs::read_to_string(&hooks).unwrap(),
        "initialize:42|changed\nenable:42|changed\n"
    );
    restarted.shutdown_with_host();
}

#[test]
fn another_project_does_not_inherit_window_fields_from_the_same_plugin_type() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let marker = first.path().join("value.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("project")]
public sealed class Window : EditorWindow {
    public int Value = 1;
    [MenuItem("Tests/Set")] public static void Set() => EditorWindows.Open<Window>().Value = 42;
    [MenuItem("Tests/Read")] public static void Read() => System.IO.File.WriteAllText(MARKER, EditorWindows.Open<Window>().Value.ToString());
}
"#.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), first.path(), &source);
    let other_assembly = second.path().join(format!("{FIXTURE_ASSEMBLY}.dll"));
    std::fs::copy(&assembly, &other_assembly).unwrap();
    let services = super::windows::window_services();
    let install = |path: &std::path::Path| {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(path), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    install(&assembly);
    services.execute_extension_command("menu:Tests/Set").unwrap();
    services.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "42");
    install(&other_assembly);
    services.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "1");
    services.shutdown_with_host();
}

#[test]
fn unload_failure_after_capture_still_saves_window_state_on_reload_and_shutdown() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let marker = project.path().join("value.txt");
    let source = r#"
using System;
using System.Runtime.Loader;
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("unload.fail")]
public sealed class UnloadFailWindow : EditorWindow
{
    public int Value = 1;

    [MenuItem("Tests/Set First")]
    public static void SetFirst() => EditorWindows.Open<UnloadFailWindow>().Value = 42;

    [MenuItem("Tests/Set Second")]
    public static void SetSecond() => EditorWindows.Open<UnloadFailWindow>().Value = 99;

    [MenuItem("Tests/Arm Unload Throw")]
    public static void ArmUnloadThrow()
    {
        AssemblyLoadContext.GetLoadContext(typeof(UnloadFailWindow).Assembly)!.Unloading +=
            _ => throw new InvalidOperationException("unload boom");
    }

    [MenuItem("Tests/Read")]
    public static void Read() =>
        System.IO.File.WriteAllText(MARKER, EditorWindows.Open<UnloadFailWindow>().Value.ToString());
}
"#
    .replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), project.path(), &source);
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let storage = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, project.path()).unwrap();

    // Part A: unload fails after capture during reload.
    let first = window_services();
    install_persisted(&first, &assembly, &storage);
    first.execute_extension_command("menu:Tests/Set First").unwrap();
    first.execute_extension_command("menu:Tests/Arm Unload Throw").unwrap();
    {
        let _host = first.extension_scope();
        let state = crate::managed_editor::ManagedWindowStateInput::load(storage.clone());
        let err = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), Some(&state), &[], &|_| Ok(()))
            .unwrap_err();
        assert!(err.to_string().contains("unload boom"), "{err}");
    }
    first.shutdown_with_host();
    drop(first);

    let after_reload_fail = window_services();
    install_persisted(&after_reload_fail, &assembly, &storage);
    after_reload_fail.execute_extension_command("menu:Tests/Read").unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "42",
        "reload unload failure after capture must still persist captured window state"
    );

    // Part B: unload fails after capture during shutdown.
    after_reload_fail
        .execute_extension_command("menu:Tests/Set Second")
        .unwrap();
    after_reload_fail
        .execute_extension_command("menu:Tests/Arm Unload Throw")
        .unwrap();
    after_reload_fail.shutdown_with_host();
    drop(after_reload_fail);

    let after_shutdown_fail = window_services();
    install_persisted(&after_shutdown_fail, &assembly, &storage);
    after_shutdown_fail
        .execute_extension_command("menu:Tests/Read")
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "99",
        "shutdown unload failure after capture must still persist captured window state"
    );
    after_shutdown_fail.shutdown_with_host();
}

#[test]
fn first_load_with_no_prior_session_logs_no_window_state_warning() {
    use tracing_subscriber::layer::SubscriberExt;

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    let _ = crate::managed_editor::shutdown_startup_session();

    let (sender, receiver) = acacia_console::LogCollector::channel();
    let mut logs = crate::logs::LogService::new(receiver);
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    let _subscriber = acacia_tracing_test_support::set_subscriber(subscriber);

    let services = window_services();
    {
        let _host = services.extension_scope();
        CoreClrDeclarationProducer
            .startup_declarations(None, None, &[], &|_| Ok(()))
            .unwrap();
    }
    logs.drain_into(&mut services.session().borrow_mut(), 1024);
    let snapshot = services.session().borrow().snapshot();
    let warnings: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains("Acacia editor window state could not be read"))
        .collect();
    services.shutdown_with_host();
    assert!(
        warnings.is_empty(),
        "first load with no prior session must not log a window state read warning: {warnings:?}"
    );
}
