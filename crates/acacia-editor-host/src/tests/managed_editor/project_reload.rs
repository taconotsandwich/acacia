use super::declaration_differential::{
    FIXTURE_ASSEMBLY, MANAGED_TEST_LOCK, dotnet_build, fixture_project, managed_editor_dir, write,
};
use super::*;
use crate::test_support::managed_editor::build_fixture_assembly;
use acacia_project::native_plugins::play_image::image_root;
use fixture::build_rust_project_metadata as rebuild;

fn project_manifest(has_plugin: bool) -> String {
    let mut manifest = String::from(
        "[project]\nname = \"declarations\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    );
    if has_plugin {
        manifest.push_str("[native_plugins]\nfixture = { path = \"plugin\", importers = false }\n");
    }
    manifest
}

fn fixture() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let plugin = project.path().join("plugin");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::write(project.path().join("acacia.toml"), project_manifest(true)).unwrap();
    let facade = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia");
    std::fs::write(
        plugin.join("Cargo.toml"),
        format!(
            concat!(
                "[package]\nname = \"declaration-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
                "[dependencies]\n",
                "acacia = {{ path = {:?}, default-features = false, features = [\"std\", \"script\"] }}\n",
            ),
            facade.canonicalize().unwrap().to_str().unwrap(),
        ),
    )
    .unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugin"]).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/managed_editor/rust_fixture_plugin.rs"),
        plugin.join("src/declarations.rs"),
    )
    .unwrap();
    std::fs::write(
        plugin.join("src/lib.rs"),
        "use acacia::__private::script as script_api;\n\ninclude!(\"declarations.rs\");\n",
    )
    .unwrap();
    project
}

fn load(project: &Path) -> ManagedEditorDeclarations {
    load_project_startup_declarations(
        project,
        None,
        None,
        None,
        &Default::default(),
        &|| Ok(()),
        &crate::managed_editor::NativeLibraries::new,
    )
    .unwrap()
    .document
}

#[test]
fn an_unbuilt_project_does_not_resolve_its_native_build_graph_for_declarations() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), project_manifest(true)).unwrap();
    // A new checkout can have no downloaded plugin sources or Rust toolchain.
    // Until an image is published there is no declaration artifact to inspect.
    assert_eq!(load(project.path()), ManagedEditorDeclarations::default());
}

#[test]
fn project_artifact_rebuild_replaces_declarations_and_failed_rebuild_preserves_them() {
    let project = fixture();
    assert_eq!(load(project.path()), ManagedEditorDeclarations::default());
    rebuild(project.path()).unwrap();
    let first = load(project.path());
    assert_eq!(first, rust_fixture::declarations());
    let source = project.path().join("plugin/src/declarations.rs");
    let changed = std::fs::read_to_string(&source)
        .unwrap()
        .replace("Fixture Notes", "Rebuilt Notes")
        .replace("FixtureCameraFollowEditor", "RebuiltCameraFollowEditor");
    std::fs::write(&source, changed).unwrap();
    rebuild(project.path()).unwrap();
    let second = load(project.path());
    assert_eq!(second.windows[0].title, "Rebuilt Notes");
    assert_eq!(
        second.component_editors[0].editor_type,
        "AcaciaEditorHostFixture.RebuiltCameraFollowEditor"
    );
    assert_eq!(first.windows[0].title, "Fixture Notes");

    std::fs::write(&source, "this is not valid Rust").unwrap();
    assert!(rebuild(project.path()).is_err());
    assert_eq!(load(project.path()), second);

    std::fs::write(&source, "").unwrap();
    rebuild(project.path()).unwrap();
    let empty = load(project.path());
    assert_eq!(empty, ManagedEditorDeclarations::default());
}

#[test]
fn removed_plugins_and_other_projects_do_not_reuse_a_previous_declaration_set() {
    let project = fixture();
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("acacia.toml"), project_manifest(false)).unwrap();
    // Even a stale publication pointer is irrelevant once no Rust plugin is
    // declared. The project loader must select by the current project graph.
    let root = image_root(project.path());
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("current.json"), "stale previous image").unwrap();
    assert!(
        load_project_startup_declarations(
            project.path(),
            None,
            None,
            None,
            &Default::default(),
            &|| Ok(()),
            &crate::managed_editor::NativeLibraries::new,
        )
        .is_err()
    );
    std::fs::write(project.path().join("acacia.toml"), project_manifest(false)).unwrap();
    assert_eq!(load(project.path()), ManagedEditorDeclarations::default());
    assert_eq!(load(other.path()), ManagedEditorDeclarations::default());
}

#[test]
fn an_invalid_artifact_is_refused_after_a_valid_one() {
    let directory = tempfile::tempdir().unwrap();
    let artifact = directory.path().join("editor-declarations.json");
    std::fs::write(&artifact, rust_fixture::document_json()).unwrap();
    let producer = RustDeclarationProducer::new(artifact.clone());
    let current = producer.startup_declarations(None, None, &[], &|_| Ok(())).unwrap();
    assert_eq!(current, rust_fixture::declarations());
    std::fs::write(artifact, "invalid json").unwrap();
    assert!(producer.startup_declarations(None, None, &[], &|_| Ok(())).is_err());
}

#[test]
fn failed_project_reload_preserves_the_active_document_and_registrations() {
    crate::initialize_editor_registry();
    let project = fixture();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("declarations", project.path().display().to_string(), "ready");
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    let current = rust_fixture::declarations();
    // This fixture supplies metadata without a Rust runtime image.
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
    let root = image_root(project.path());
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("current.json"), "invalid publication").unwrap();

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
        &crate::managed_editor::NativeLibraries::new,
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
