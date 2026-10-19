use super::declaration_differential::{
    build_fixture_assembly, dotnet_build, fixture_project, managed_editor_dir, write,
    FIXTURE_ASSEMBLY, MANAGED_TEST_LOCK,
};
use super::*;
use acacia_project::native_plugins::play_image::{
    image_root, ProjectImageBuild, ProjectImageBuildOptions, ScriptImageMode,
};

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
    let script_api = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-script-rs");
    std::fs::write(plugin.join("Cargo.toml"), format!(
        "[package]\nname = \"declaration-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n[dependencies]\nacacia-script-rs = {{ path = {:?}, default-features = false, features = [\"std\", \"plugin\"] }}\n",
        script_api.canonicalize().unwrap().to_str().unwrap(),
    )).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/tests/managed_editor/rust_fixture_plugin.rs"),
        plugin.join("src/lib.rs"),
    )
    .unwrap();
    project
}

fn rebuild(project: &Path) -> Result<(), String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project).unwrap();
    let plugins =
        acacia_project::native_plugins::resolve_native_plugins(project, &manifest, None, &|| false)
            .unwrap();
    let build = ProjectImageBuild::generate(
        project,
        &plugins,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            server: false,
            mode: ScriptImageMode::Play,
            tests: false,
        },
        None,
        &|| false,
    )
    .map_err(|error| error.to_string())?;
    // Exercise the metadata half of the generated project image; no world or
    // render backend is needed to export declarations from a rebuilt plugin.
    let source = image_root(project).join("source");
    let cargo_file = source.join("Cargo.toml");
    let mut cargo: toml::Value =
        toml::from_str(&std::fs::read_to_string(&cargo_file).unwrap()).unwrap();
    let child = cargo["dependencies"]["acacia-play-child"]
        .as_table_mut()
        .unwrap();
    child.insert("default-features".to_owned(), false.into());
    child.remove("features");
    std::fs::write(cargo_file, toml::to_string(&cargo).unwrap()).unwrap();
    std::fs::write(
        source.join("src/main.rs"),
        r#"
extern crate project_script_0;
use acacia_play_child::{Command, emit_editor_declarations, emit_script_manifests};
fn main() {
    match Command::parse(std::env::args_os().skip(1)).unwrap() {
        Command::EmitScriptManifests(path) => emit_script_manifests(&path).unwrap(),
        Command::EmitEditorDeclarations(path) => emit_editor_declarations(&path).unwrap(),
        Command::Serve | Command::ProjectTests => panic!("the declaration fixture has no play backend"),
    }
}
"#,
    )
    .unwrap();
    let output = build
        .command()
        .map_err(|error| error.to_string())?
        .output()
        .unwrap();
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    build
        .publish(None, &|| false)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn load(project: &Path) -> ManagedEditorDeclarations {
    load_project_startup_declarations(project, None, None)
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
    let mut session = acacia_editor::session::EditorSession::new();
    apply_startup_inspector_editors(&mut session, &first);
    let source = project.path().join("plugin/src/lib.rs");
    let changed = std::fs::read_to_string(&source)
        .unwrap()
        .replace("Fixture Notes", "Rebuilt Notes")
        .replace("fixture.inspector.sprite", "fixture.inspector.rebuilt")
        .replace("Fixture Sprite Inspector", "Rebuilt Inspector");
    std::fs::write(&source, changed).unwrap();
    rebuild(project.path()).unwrap();
    let second = load(project.path());
    assert_eq!(second.windows[0].title, "Rebuilt Notes");
    apply_startup_inspector_editors(&mut session, &second);
    assert_eq!(
        session.inspector_editors()[0].id,
        "fixture.inspector.rebuilt"
    );
    assert_eq!(first.windows[0].title, "Fixture Notes");

    std::fs::write(&source, "this is not valid Rust").unwrap();
    assert!(rebuild(project.path()).is_err());
    assert_eq!(load(project.path()), second);

    std::fs::write(&source, "").unwrap();
    rebuild(project.path()).unwrap();
    let empty = load(project.path());
    assert_eq!(empty, ManagedEditorDeclarations::default());
    apply_startup_inspector_editors(&mut session, &empty);
    assert!(session.inspector_editors().is_empty());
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
    assert!(load_project_startup_declarations(project.path(), None, None).is_err());
    std::fs::write(project.path().join("acacia.toml"), project_manifest(false)).unwrap();
    assert_eq!(load(project.path()), ManagedEditorDeclarations::default());
    assert_eq!(load(other.path()), ManagedEditorDeclarations::default());
}

#[test]
fn invalid_artifact_does_not_replace_loaded_inspector_declarations() {
    let directory = tempfile::tempdir().unwrap();
    let artifact = directory.path().join("editor-declarations.json");
    acacia_play_child::emit_editor_declarations(&artifact).unwrap();
    let producer = RustDeclarationProducer::new(artifact.clone());
    let current = producer.startup_declarations(None, &|_| Ok(())).unwrap();
    let mut session = acacia_editor::session::EditorSession::new();
    apply_startup_inspector_editors(&mut session, &current);
    let inspectors = session.inspector_editors();
    std::fs::write(artifact, "invalid json").unwrap();
    assert!(producer.startup_declarations(None, &|_| Ok(())).is_err());
    assert_eq!(session.inspector_editors(), inspectors);
}

#[test]
fn failed_project_reload_preserves_the_active_document_and_registrations() {
    let project = fixture();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project(
        "declarations",
        project.path().display().to_string(),
        "ready",
    );
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    let current = rust_fixture::declarations();
    apply_startup_inspector_editors(&mut session, &current);
    let before = current.clone();
    let inspectors = session.inspector_editors();
    let root = image_root(project.path());
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("current.json"), "invalid publication").unwrap();

    let services = crate::startup::tests::services_for_session(session);
    *services.managed_editor().borrow_mut() = current;
    assert!(services.reload_extensions(None).is_err());
    assert_eq!(*services.managed_editor().borrow(), before);
    assert_eq!(services.session().borrow().inspector_editors(), inspectors);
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

    public override void CreateGUI()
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
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("order.txt");
    let assembly = build_fixture_assembly(
        &dotnet,
        fixture.path(),
        &reload_order_source(&marker, "first"),
    );
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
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
        .startup_declarations(Some(&assembly), &|_| Ok(()))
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

/// The library the hook-order fixture references, loaded as an editor
/// assembly of its own.
const ORDER_LIBRARY: &str = "acacia_editor_host_order_library";

#[test]
fn hooks_run_in_table_order() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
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

public static class OrderLog
{{
    public static void Write(string message) => System.IO.File.AppendAllText({}, message + "\n");
}}

public static class LibraryHooks
{{
    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("LibraryHooks.Run");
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

public static class Beta
{
    [OnCodeInitializing]
    private static void B() => OrderLog.Write("Beta.B");

    [OnCodeInitializing]
    private static void A() => OrderLog.Write("Beta.A");
}

public static class Alpha
{
    [OnCodeInitializing, ExecutionOrder(5)]
    private static void Last() => OrderLog.Write("Alpha.Last");

    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("Alpha.Run");
}

[ExecutionOrder(-5)]
public static class Zeta
{
    [OnCodeInitializing]
    private static void Run() => OrderLog.Write("Zeta.Run");
}
"#,
    );
    dotnet_build(&plugin_project, &plugin, &[]);
    let output = plugin.join("bin/Debug/net10.0");
    // The referencing assembly first, so only reference order puts the
    // library's hook ahead of the plugin's.
    let paths = [FIXTURE_ASSEMBLY, ORDER_LIBRARY]
        .map(|name| output.join(format!("{name}.dll")).display().to_string());
    let document = super::super::bootstrap::coreclr_declarations(&paths, &|_| Ok(())).unwrap();

    let ran: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        ran,
        [
            "Zeta.Run",
            "LibraryHooks.Run",
            "Alpha.Run",
            "Beta.A",
            "Beta.B",
            "Alpha.Last"
        ]
    );
    let listed: Vec<String> = document
        .hooks
        .iter()
        .filter(|hook| hook.kind == "codeInitializing")
        .map(|hook| format!("{}.{}", hook.type_name, hook.method))
        .collect();
    assert_eq!(
        listed, ran,
        "the document lists hooks in the order they run"
    );
    shutdown_startup_session().unwrap();
}
