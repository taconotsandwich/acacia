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
        project.path().join("acacia.toml"),
        "[project]\nname = \"declarations\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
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
    std::fs::write(project.path().join("acacia.toml"), "not a project manifest").unwrap();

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

    public override void OnEnable() => ReloadOrder.Log("enable " + Kept);

    protected override void CreateGui(EditorGui gui)
    {{
        ReloadOrder.Log("gui");
        Kept = "{generation}";
    }}

    public override void OnDisable() => ReloadOrder.Log("disable " + Kept);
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

    public override void OnEnable()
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
            state: None,
            packages: paths.to_vec(),
            project: None,
            engine_packages: Vec::new(),
        },
        &|_| Ok(()),
        &|| {},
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
        project.path().join("acacia.toml"),
        "[project]\nname = \"validate-pure\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let retired = std::cell::Cell::new(0usize);
    struct StopFailsProducer;
    impl DeclarationProducer for StopFailsProducer {
        fn reload_declarations(
            &self,
            _: Option<&Path>,
            _: Option<&EditorWindowStateLocation>,
            _: &[String],
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn(),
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
        project.path().join("acacia.toml"),
        format!("[project]\nname = \"{name}\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n"),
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
            _: Option<&Path>,
            _: Option<&EditorWindowStateLocation>,
            _: &[String],
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            before_stop: &dyn Fn(),
            after_stop: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations::default();
            validate(&candidate)?;
            before_stop();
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
            _: Option<&Path>,
            _: Option<&EditorWindowStateLocation>,
            _: &[String],
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            before_stop: &dyn Fn(),
            _: &dyn Fn() -> Result<NativeLibraries, ManagedEditorLoadError>,
        ) -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
            let candidate = ManagedEditorDeclarations::default();
            validate(&candidate)?;
            before_stop();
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

    struct ValidateFailsProducer;
    impl DeclarationProducer for ValidateFailsProducer {
        fn reload_declarations(
            &self,
            _: Option<&Path>,
            _: Option<&EditorWindowStateLocation>,
            _: &[String],
            validate: &dyn Fn(&ManagedEditorDeclarations) -> Result<(), ManagedEditorLoadError>,
            _: &dyn Fn(),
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
    services.shutdown_with_host();
}
