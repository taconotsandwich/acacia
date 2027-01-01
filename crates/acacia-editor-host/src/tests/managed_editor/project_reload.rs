use super::declaration_differential::{
    FIXTURE_ASSEMBLY, MANAGED_TEST_LOCK, dotnet_build, fixture_project, managed_editor_dir, write,
};
use super::*;
use crate::test_support::managed_editor::build_fixture_assembly;

#[test]
fn failed_project_reload_preserves_the_active_document_and_registrations() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("declarations.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("declarations", project.path().display().to_string(), "ready");
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    let current = rust_fixture::declarations();
    // The fixture supplies declarations without any code behind them.
    apply_startup_component_editors(
        &mut session,
        &LoadedEditorDeclarations::from_provider(current.clone(), ExtensionProvider::CoreClr),
        &[],
    );
    let before = current.clone();
    let editors = session.component_editors();
    assert_eq!(
        editors,
        ["script://GameAssembly/Acacia.Engine.Cameras2D.CameraFollow2D"]
    );
    std::fs::write(project.path().join("declarations.acaprj"), "not a project manifest").unwrap();

    let services = crate::editor_services::fixture::services_for_session(session);
    *services.managed_editor().borrow_mut() = current;
    assert!(services.reload_extensions(None).is_err());
    assert_eq!(*services.managed_editor().borrow(), before);
    assert_eq!(services.session().borrow().component_editors(), editors);
}

/// A window and one hook of each code lifecycle kind, all logging to `marker`
/// as `generation:event`, so one file records the order a reload runs them in.
/// The load context's `Unloading` event marks the unload itself.
fn reload_order_source(marker: &Path, generation: &str) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class ReloadOrder
{{
    internal static void Log(string message) =>
        System.IO.File.AppendAllText({marker}, "{generation}:" + message + "\n");

    [OnCodeDeinitializing]
    private static void Deinitializing() => Log("deinitializing");

    [OnCodeUnloading]
    private static void Unloading() => Log("unloading");

    [OnCodeLoaded]
    private static void Loaded()
    {{
        Log("loaded");
        System.Runtime.Loader.AssemblyLoadContext.GetLoadContext(typeof(ReloadOrder).Assembly)!.Unloading +=
            _ => Log("unload");
    }}

    [OnCodeInitializing]
    private static void Initializing()
    {{
        Log("initializing");
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor("fixture.reload.order", "Order", "Fixture", DockArea.Right),
            () => new OrderWindow());
    }}
}}

public sealed class OrderWindow : EditorWindow
{{
    public string Kept = "fresh";

    public OrderWindow() => ReloadOrder.Log("construct");

    protected override void OnEnable() => ReloadOrder.Log("enable " + Kept);

    protected override void CreateGui(EditorGui gui)
    {{
        ReloadOrder.Log("gui");
        Kept = "{generation}";
    }}

    protected override void OnDisable() => ReloadOrder.Log("disable " + Kept);
}}
"#
    )
}

fn drain(marker: &Path) -> String {
    let value = std::fs::read_to_string(marker).unwrap_or_default();
    write(marker, "");
    value
}

#[test]
fn reload_runs_disable_unload_load_restore_enable_in_order() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("order.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &reload_order_source(&marker, "first"));
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    open_window("fixture.reload.order").unwrap();
    assert_eq!(
        drain(&marker),
        "first:loaded\nfirst:initializing\nfirst:construct\nfirst:enable fresh\nfirst:gui\n"
    );

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &reload_order_source(&marker, "next"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    // The old code finishes and unloads before any new code runs, and the
    // window comes back holding the old instance's field before its OnEnable.
    assert_eq!(
        drain(&marker),
        concat!(
            "first:deinitializing\n",
            "first:disable first\n",
            "first:unloading\n",
            "first:unload\n",
            "next:loaded\n",
            "next:construct\n",
            "next:initializing\n",
            "next:enable first\n",
            "next:gui\n",
        )
    );

    shutdown_startup_session().unwrap();
    assert_eq!(
        drain(&marker),
        "next:deinitializing\nnext:disable next\nnext:unloading\nnext:unload\n"
    );
}

fn unload_write_window_source(marker: &Path, generation: &str, unload_value: Option<&str>) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let unload_write = match unload_value {
        Some(value) => format!("if (UnloadWindow.Current is not null) UnloadWindow.Current.Kept = \"{value}\";"),
        None => String::new(),
    };
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class UnloadWriteFixture
{{
    internal static void Log(string message) =>
        System.IO.File.AppendAllText({marker}, "{generation}:" + message + "\n");

    [OnCodeUnloading]
    private static void Unloading()
    {{
        {unload_write}
        Log("unloading");
    }}

    [OnCodeInitializing]
    private static void Initializing() =>
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor("fixture.reload.unload-write", "Unload Write", "Fixture", DockArea.Right),
            () => new UnloadWindow());
}}

public sealed class UnloadWindow : EditorWindow
{{
    internal static UnloadWindow? Current;
    public string Kept = "fresh";

    protected override void OnEnable()
    {{
        Current = this;
        UnloadWriteFixture.Log("enable " + Kept);
    }}

    protected override void CreateGui(EditorGui gui) => Kept = "{generation}";
}}
"#
    )
}

#[test]
fn restored_windows_see_fields_written_by_unload_hooks() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("order.txt");
    let assembly = build_fixture_assembly(
        &dotnet,
        fixture.path(),
        &unload_write_window_source(&marker, "first", Some("written-in-unloading")),
    );
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    open_window("fixture.reload.unload-write").unwrap();
    assert_eq!(drain(&marker), "first:enable fresh\n");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &unload_write_window_source(&marker, "next", None),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert_eq!(drain(&marker), "first:unloading\nnext:enable written-in-unloading\n");

    shutdown_startup_session().unwrap();
}

/// A menu item that never finishes: it yields to the editor forever and
/// logs each turn to `marker`.
fn endless_menu_item_source(marker: &Path) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class Endless
{{
    [MenuItem("Fixture/Endless")]
    private static async void Run()
    {{
        while (true)
        {{
            await System.Threading.Tasks.Task.Yield();
            System.IO.File.AppendAllText({marker}, "turn\n");
        }}
    }}
}}
"#
    )
}

#[test]
fn a_reload_cuts_off_a_menu_item_that_never_settles_and_names_it_in_the_console() {
    use tracing_subscriber::layer::SubscriberExt;

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("turns.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &endless_menu_item_source(&marker));
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    execute_command("menu:Fixture/Endless").unwrap();
    assert!(tick_session().unwrap().ran, "the menu item resumes at a tick");

    let (sender, logs) = acacia_console::LogCollector::channel();
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        producer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .expect("the reload goes on once the grace has passed");
    });
    let turns = std::fs::read_to_string(&marker).unwrap();
    assert!(
        !tick_session().unwrap().ran,
        "none of the old code's work is left to run"
    );
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        turns,
        "the menu item runs no more"
    );

    let mut session = acacia_editor::session::EditorSession::new();
    crate::logs::LogService::new(logs).drain_into(&mut session, 10);
    let reports: Vec<_> = session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| (entry.level, entry.message.clone()))
        .collect();
    let [(level, message)] = reports.as_slice() else {
        panic!("one cut-off report, not {reports:?}");
    };
    assert_eq!(*level, acacia_editor::state::ConsoleLevel::Warn);
    assert!(message.contains("cut off: menu item 'Fixture/Endless'."), "{message}");
    assert!(
        message.contains("had 0.1 s to end"),
        "the host's grace reaches the editor code: {message}"
    );
    shutdown_startup_session().unwrap();
}

/// The library the hook-order fixture references, loaded as an editor
/// assembly of its own.
const ORDER_LIBRARY: &str = "acacia_editor_host_order_library";

#[test]
fn hooks_run_in_table_order() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("hooks.txt");
    let library = fixture.path().join("library");
    let plugin = fixture.path().join("plugin");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(&plugin).unwrap();
    let library_project = library.join("library.csproj");
    write(
        &library_project,
        &fixture_project(&dotnet).replace(FIXTURE_ASSEMBLY, ORDER_LIBRARY),
    );
    write(
        &library.join("Library.cs"),
        &format!(
            r#"
using Acacia.Editor;

namespace AcaciaEditorHostFixture.HookOrder;

public static class OrderLog
{{
    public static void Write(string message) => System.IO.File.AppendAllText({}, message + "\n");
}}

public static class LibraryHooks
{{
    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.LibraryHooks.Run");
}}
"#,
            serde_json::to_string(marker.to_str().unwrap()).unwrap()
        ),
    );
    let plugin_project = plugin.join("fixture.csproj");
    write(
        &plugin_project,
        &fixture_project(&dotnet).replace(
            "</Project>",
            &format!(
                "<ItemGroup><ProjectReference Include=\"{}\" /></ItemGroup></Project>",
                library_project.display()
            ),
        ),
    );
    write(
        &plugin.join("FixturePlugin.cs"),
        r#"
using Acacia.Editor;
using Acacia.Engine;

namespace AcaciaEditorHostFixture.HookOrder;

public static class Beta
{
    [OnCodeInitializing]
    private static void B() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.Beta.B");

    [OnCodeInitializing]
    private static void A() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.Beta.A");
}

public static class Alpha
{
    [OnCodeInitializing, ExecutionOrder(5)]
    private static void Last() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.Alpha.Last");

    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.Alpha.Run");
}

[ExecutionOrder(-5)]
public static class Zeta
{
    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("AcaciaEditorHostFixture.HookOrder.Zeta.Run");
}
"#,
    );
    dotnet_build(&plugin_project, &plugin, &[]);
    let output = plugin.join("bin/Debug/net10.0");
    // The referencing assembly first, so only reference order puts the
    // library's hook ahead of the plugin's.
    let paths = [FIXTURE_ASSEMBLY, ORDER_LIBRARY].map(|name| output.join(format!("{name}.dll")).display().to_string());
    let document = super::super::bootstrap::coreclr_declarations(
        &super::super::paths::EditorPluginPaths {
            project_identity: None,
            saved_windows: None,
            packages: paths.to_vec(),
            project: None,
            engine_packages: Vec::new(),
        },
        None,
        &|_| Ok(()),
        &|| Ok(()),
        &|| Ok(Default::default()),
    )
    .unwrap();

    let ran: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        ran,
        [
            "AcaciaEditorHostFixture.HookOrder.Zeta.Run",
            "AcaciaEditorHostFixture.HookOrder.LibraryHooks.Run",
            "AcaciaEditorHostFixture.HookOrder.Alpha.Run",
            "AcaciaEditorHostFixture.HookOrder.Beta.A",
            "AcaciaEditorHostFixture.HookOrder.Beta.B",
            "AcaciaEditorHostFixture.HookOrder.Alpha.Last"
        ]
    );
    let listed: Vec<String> = document
        .hooks
        .iter()
        .filter(|hook| hook.kind == "codeInitializing")
        .filter(|hook| {
            matches!(
                hook.type_name.as_str(),
                "AcaciaEditorHostFixture.HookOrder.Zeta"
                    | "AcaciaEditorHostFixture.HookOrder.LibraryHooks"
                    | "AcaciaEditorHostFixture.HookOrder.Alpha"
                    | "AcaciaEditorHostFixture.HookOrder.Beta"
            )
        })
        .map(|hook| format!("{}.{}", hook.type_name, hook.method))
        .collect();
    assert_eq!(listed, ran, "the document lists hooks in the order they run");
    shutdown_startup_session().unwrap();
}

#[test]
fn candidate_validation_does_not_retire_linked_editors_before_stop() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("validate-pure.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let retired = std::cell::Cell::new(0usize);
    struct StopFailsProducer;
    impl DeclarationProducer for StopFailsProducer {
        fn reload_declarations(
            &self,
            _: DeclarationLoadRequest<'_>,
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations {
                commands: vec![CommandDeclaration {
                    id: "candidate.command".into(),
                    display_name: "Candidate".into(),
                    category: "Test".into(),
                    description: String::new(),
                }],
                ..Default::default()
            };
            validate(&candidate)?;
            Err(ManagedEditorLoadError::BootstrapFailed {
                code: -2,
                detail: "managed stop failed".into(),
            })
        }
    }
    let linked = LinkedDeclarations {
        plugins: ["fixture".into()].into(),
        document: ManagedEditorDeclarations {
            commands: vec![CommandDeclaration {
                id: "other.command".into(),
                display_name: "Other".into(),
                category: "Test".into(),
                description: String::new(),
            }],
            ..Default::default()
        },
    };
    let result = load_project_startup_declarations(
        project.path(),
        Some(&StopFailsProducer),
        None,
        None,
        &linked,
        ReloadHooks {
            before_stop: &|| {},
            retire_rust: &|| {
                retired.set(retired.get() + 1);
                Ok(())
            },
            replace_native_plugins: &NativeLibraries::new,
        },
    );
    assert!(result.is_err());
    assert_eq!(retired.get(), 0, "validate must not retire linked editors before stop");
}

fn linked_reload_fixture(
    name: &str,
) -> (
    tempfile::TempDir,
    std::rc::Rc<crate::editor_services::EditorServices>,
    LinkedDeclarations,
) {
    crate::initialize_editor_registry();
    managed_editor_dir();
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
    let linked_fixture = LinkedDeclarations::of(
        &acacia_editor_rs::LinkedEditorSession::default(),
        [crate::editor_services::rust_extensions::linked_tests::FIXTURE_PLUGIN.to_owned()].into(),
    )
    .unwrap();
    crate::editor_services::fixture::install_linked_editors(
        &services,
        project.path(),
        &[crate::editor_services::rust_extensions::linked_tests::FIXTURE_PLUGIN],
    );
    assert_eq!(services.rust_providers(), [ExtensionProvider::Linked]);
    assert!(!services.managed_editor().borrow().commands.is_empty());
    (project, services, linked_fixture)
}

#[test]
fn post_stop_reload_failure_falls_back_to_builtin_with_error_and_notification() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_project, services, linked_fixture) = linked_reload_fixture("post-stop-fallback");

    struct CommitFailsProducer;
    impl DeclarationProducer for CommitFailsProducer {
        fn reload_declarations(
            &self,
            _: DeclarationLoadRequest<'_>,
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
            after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations::default();
            validate(&candidate)?;
            before_stop()?;
            after_stop()?;
            Err(ManagedEditorLoadError::BootstrapFailed {
                code: -2,
                detail: "commit exploded".into(),
            })
        }
    }

    let err = services
        .reload_extensions_with(None, &CommitFailsProducer, &|| Ok(linked_fixture.clone()))
        .unwrap_err();
    assert!(err.to_string().contains("commit exploded"), "{err}");
    assert!(services.rust_providers().is_empty());
    assert!(
        !services
            .managed_editor()
            .borrow()
            .commands
            .iter()
            .any(|command| command.id.contains("Fixture"))
    );
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error
                && entry.message.contains("fell back to built-in declarations")
                && entry.message.contains("commit exploded"))
    );
    let notifications = services.take_notifications();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].kind, crate::notifications::NotificationKind::Error);
    assert!(notifications[0].message.contains("commit exploded"));
    assert!(services.take_notifications().is_empty());
    services.shutdown_with_host();
}

#[test]
fn before_stop_failure_falls_back_to_builtin_with_error_and_notification() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_project, services, linked_fixture) = linked_reload_fixture("stop-fallback");

    struct StopFailsProducer;
    impl DeclarationProducer for StopFailsProducer {
        fn reload_declarations(
            &self,
            _: DeclarationLoadRequest<'_>,
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations::default();
            validate(&candidate)?;
            before_stop()?;
            Err(ManagedEditorLoadError::BootstrapFailed {
                code: -2,
                detail: "managed stop failed".into(),
            })
        }
    }

    let err = services
        .reload_extensions_with(None, &StopFailsProducer, &|| Ok(linked_fixture.clone()))
        .unwrap_err();
    assert!(err.to_string().contains("managed stop failed"), "{err}");
    assert!(services.rust_providers().is_empty());
    assert!(
        !services
            .managed_editor()
            .borrow()
            .commands
            .iter()
            .any(|command| command.id.contains("Fixture"))
    );
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error
                && entry.message.contains("fell back to built-in declarations")
                && entry.message.contains("managed stop failed"))
    );
    let notifications = services.take_notifications();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].kind, crate::notifications::NotificationKind::Error);
    assert!(notifications[0].message.contains("managed stop failed"));
    services.shutdown_with_host();
}

#[test]
fn validation_failure_keeps_old_declarations_and_linked_editors_without_notification() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let (_project, services, linked_fixture) = linked_reload_fixture("validate-failure");
    let before = services.managed_editor().borrow().clone();
    let before_console = services.session().borrow().snapshot().console_entries.len();

    struct ValidateFailsProducer;
    impl DeclarationProducer for ValidateFailsProducer {
        fn reload_declarations(
            &self,
            _: DeclarationLoadRequest<'_>,
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations::default();
            validate(&candidate)?;
            Err(ManagedEditorLoadError::Project("candidate rejected".into()))
        }
    }

    let err = services
        .reload_extensions_with(None, &ValidateFailsProducer, &|| Ok(linked_fixture.clone()))
        .unwrap_err();
    assert!(err.to_string().contains("candidate rejected"), "{err}");
    assert_eq!(services.rust_providers(), [ExtensionProvider::Linked]);
    assert_eq!(*services.managed_editor().borrow(), before);
    assert!(services.take_notifications().is_empty());
    let snapshot = services.session().borrow().snapshot();
    let warnings: Vec<_> = snapshot.console_entries[before_console..]
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].level, acacia_editor::state::ConsoleLevel::Warn);
    assert!(warnings[0].message.contains("Reloading editor plugins failed:"));
    assert!(warnings[0].message.contains("Previously loaded code keeps running."));
    services.shutdown_with_host();
}

fn kept_window_source(marker: &Path, conflict: bool) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let hook = if conflict {
        r#"[OnCodeInitializing]
    private static void Conflict() =>
        EditorCommandRegistry.Register(new CommandDescriptor("conflict.command", "Conflict", "Tests", ""), _ => { });"#
    } else {
        ""
    };
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

[EditorWindow("kept.reload")]
public sealed class KeptReloadWindow : EditorWindow
{{
    public int Value = 1;

    [MenuItem("Tests/Set")]
    public static void Set() => EditorWindows.Open<KeptReloadWindow>().Value = 42;

    [MenuItem("Tests/Read")]
    public static void Read() =>
        System.IO.File.WriteAllText({marker}, EditorWindows.Open<KeptReloadWindow>().Value.ToString());

    {hook}
}}
"#
    )
}

fn services_for_reload(
    project: &Path,
    name: &str,
    user_root: Option<&Path>,
) -> std::rc::Rc<crate::editor_services::EditorServices> {
    crate::initialize_editor_registry();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project(name, project.display().to_string(), "ready");
    let dock = match user_root {
        Some(root) => {
            acacia_editor::dock::controller::DockState::with_paths(acacia_paths::AcaciaPaths::from_root(root))
        }
        None => acacia_editor::dock::controller::DockState::new(),
    };
    let (_, logs) = acacia_console::LogCollector::channel();
    std::rc::Rc::new(
        crate::editor_services::EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(
                acacia_editor::session::EditorSession::from_state(state),
            )),
            managed_editor: Default::default(),
            dock,
            world_views: None,
            logs,
        })
        .unwrap(),
    )
}

fn conflict_linked() -> LinkedDeclarations {
    LinkedDeclarations {
        plugins: ["fixture".into()].into(),
        document: ManagedEditorDeclarations {
            commands: vec![CommandDeclaration {
                id: "conflict.command".into(),
                display_name: "Conflict".into(),
                category: "Tests".into(),
                description: String::new(),
            }],
            ..Default::default()
        },
    }
}

fn assert_windows_survive_fallback(with_file: bool, commit_throws: bool) {
    let dotnet = managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let marker = project.path().join("value.txt");
    std::fs::write(
        project.path().join("window-fallback.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let assembly = build_fixture_assembly(&dotnet, project.path(), &kept_window_source(&marker, false));
    let services = services_for_reload(project.path(), "window-fallback", with_file.then_some(user.path()));
    let linked = conflict_linked();

    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| Ok(linked.clone()))
        .unwrap();
    {
        let _host = services.extension_scope();
        execute_command("menu:Tests/Set").unwrap();
    }

    if commit_throws {
        let err = services
            .reload_extensions_with(Some(&assembly), &CommitThrowsProducer, &|| Ok(linked.clone()))
            .unwrap_err();
        assert!(
            err.to_string().contains("EditorBridgeUnavailableException"),
            "with_file={with_file}: {err}"
        );
    } else {
        write(
            &project.path().join("FixturePlugin.cs"),
            &kept_window_source(&marker, true),
        );
        dotnet_build(&project.path().join("fixture.csproj"), project.path(), &[]);
        let err = services
            .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| Ok(linked.clone()))
            .unwrap_err();
        assert!(
            err.to_string().contains("conflict.command"),
            "with_file={with_file}: {err}"
        );
        write(
            &project.path().join("FixturePlugin.cs"),
            &kept_window_source(&marker, false),
        );
        dotnet_build(&project.path().join("fixture.csproj"), project.path(), &[]);
    }

    assert!(services.rust_providers().is_empty(), "with_file={with_file}");
    assert_eq!(services.take_notifications().len(), 1, "with_file={with_file}");

    services
        .reload_extensions_with(Some(&assembly), &CoreClrDeclarationProducer, &|| Ok(linked.clone()))
        .unwrap();
    {
        let _host = services.extension_scope();
        execute_command("menu:Tests/Read").unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "42",
        "with_file={with_file}, commit_throws={commit_throws}"
    );
    services.shutdown_with_host();
}

struct CommitThrowsProducer;
impl DeclarationProducer for CommitThrowsProducer {
    fn reload_declarations(
        &self,
        request: DeclarationLoadRequest<'_>,
        validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
        before_stop: &dyn Fn() -> Result<(), ManagedEditorLoadError>,
        after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
    ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
        let _load = super::bootstrap::STARTUP_LOAD_GATE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let dotnet_dir = super::paths::resolve_dotnet_dir().unwrap();
        let runtime_config = super::required_file(dotnet_dir.join("Acacia.Editor.runtimeconfig.json")).unwrap();
        let editor_dll = super::required_file(dotnet_dir.join("Acacia.Editor.dll")).unwrap();
        let mut paths = super::paths::editor_plugin_paths(request.extra_plugin_assembly);
        paths.project_identity = request.project_root.map(acacia_paths::project_path_key).or_else(|| {
            request
                .window_state
                .map(|state| state.location.project_identity.clone())
        });
        if let Some(state) = request.window_state {
            paths.saved_windows = Some(state.saved_windows.clone());
        }
        paths.engine_packages = request.engine_packages.to_vec();
        let plugin_paths_json = paths.to_json();
        let host = super::shared_managed_editor_host(&runtime_config).unwrap();
        super::live_host::bind(host.runtime(), &editor_dll).unwrap();
        let runtime = host.runtime();
        // SAFETY: `EditorPluginBootstrap` declares these `UnmanagedCallersOnly` entries with these signatures.
        let load: super::bootstrap::StartupStringResultFn = unsafe {
            runtime
                .get_function_pointer(&editor_dll, super::bootstrap::BOOTSTRAP_TYPE, "LoadStartupDeclarations")
                .unwrap()
        };
        // SAFETY: as above.
        let free: super::bootstrap::FreeStartupDeclarationsFn = unsafe {
            runtime
                .get_function_pointer(&editor_dll, super::bootstrap::BOOTSTRAP_TYPE, "FreeStartupDeclarations")
                .unwrap()
        };
        // SAFETY: as above.
        let stop: extern "C" fn() -> i32 = unsafe {
            runtime
                .get_function_pointer(&editor_dll, super::bootstrap::BOOTSTRAP_TYPE, "StopStartupSession")
                .unwrap()
        };
        // SAFETY: as above.
        let commit: super::bootstrap::StartupStringResultFn = unsafe {
            runtime
                .get_function_pointer(
                    &editor_dll,
                    super::bootstrap::BOOTSTRAP_TYPE,
                    "CommitStartupDeclarations",
                )
                .unwrap()
        };
        // SAFETY: `EditorPluginBootstrap.ReadStartupError` follows the two-phase reader ABI.
        let read: unsafe extern "C" fn(*mut u8, i32) -> i32 = unsafe {
            runtime
                .get_function_pointer(&editor_dll, super::bootstrap::BOOTSTRAP_TYPE, "ReadStartupError")
                .unwrap()
        };
        let mut result_ptr = std::ptr::null_mut();
        let mut result_len = 0i32;
        let bytes = plugin_paths_json.as_bytes();
        // SAFETY: `bytes` is live for `bytes.len()` bytes and both out-parameters point to live locals.
        let rc = unsafe { load(bytes.as_ptr(), bytes.len() as i32, &mut result_ptr, &mut result_len) };
        assert_eq!(rc, 0, "{}", super::bootstrap::read_error(runtime, &editor_dll));
        // SAFETY: `load` succeeded and keeps the buffer pinned until `free`.
        let candidate_json =
            std::str::from_utf8(unsafe { std::slice::from_raw_parts(result_ptr, result_len as usize) }).unwrap();
        let candidate = super::declarations::parse_declarations(candidate_json).unwrap();
        validate(&candidate).unwrap();
        before_stop().unwrap();
        assert_eq!(stop(), 0, "{}", super::bootstrap::read_error(runtime, &editor_dll));
        super::bootstrap::persist_captured_window_state(runtime, &editor_dll);
        let libraries = serde_json::to_vec(&after_stop().unwrap()).unwrap();
        let (code, detail) = std::thread::spawn(move || {
            let mut committed_ptr = std::ptr::null_mut();
            let mut committed_len = 0i32;
            // SAFETY: `libraries` is live for `libraries.len()` bytes and both out-parameters point to live locals.
            let code = unsafe {
                commit(
                    libraries.as_ptr(),
                    libraries.len() as i32,
                    &mut committed_ptr,
                    &mut committed_len,
                )
            };
            // SAFETY: `ReadStartupError` follows the two-phase reader ABI on this thread where `_startupError` lives.
            let detail = match unsafe { acacia_editor_protocol::callback::read_bytes(|buf, cap| read(buf, cap)) } {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(error) => format!("failed reading error: {error:?}"),
            };
            (code, detail)
        })
        .join()
        .unwrap();
        free();
        assert_ne!(code, 0, "commit on another thread must fail");
        Err(ManagedEditorLoadError::BootstrapFailed { code, detail })
    }
}

#[test]
fn post_commit_validate_failure_preserves_windows_across_builtin_fallback() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    for with_file in [true, false] {
        assert_windows_survive_fallback(with_file, false);
    }
}

#[test]
fn commit_throw_preserves_windows_across_builtin_fallback() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    for with_file in [true, false] {
        assert_windows_survive_fallback(with_file, true);
    }
}
