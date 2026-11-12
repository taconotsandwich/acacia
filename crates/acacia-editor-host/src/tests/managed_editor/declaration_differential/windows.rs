use super::*;

pub(super) fn window_services() -> std::rc::Rc<crate::editor_services::EditorServices> {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        render_coordinator::VisibleRenderers,
        viewport_contract::ViewportRenderer,
    };
    let (_, logs) = acacia_console::LogCollector::channel();
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let renderer = || ViewportRenderer::new_without_gpu(1, 1);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let renderer = || ViewportRenderer::new(1, 1);
    std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(
                acacia_editor::session::EditorSession::new(),
            )),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
            },
            thumbnail_renderer: renderer(),
            logs,
        })
        .unwrap(),
    )
}

#[test]
fn window_hooks_follow_dock_focus_selection_hierarchy_and_asset_changes() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("hooks.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("hooks")]
public sealed class Hooks : EditorWindow
{
    private static void Log(string name) => System.IO.File.AppendAllText(MARKER, name + "\n");
    public override void OnFocus() => Log("focus");
    public override void OnLostFocus() => Log("lost");
    public override void OnSelectionChanged() => Log("selection");
    protected override void OnHierarchyChanged() => Log("hierarchy");
    protected override void OnProjectChanged() => Log("project");
    protected override void OnBecameVisible() => Log("visible");
    protected override void OnBecameInvisible() => Log("invisible");
}
"#
    .replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &source);
    let services = window_services();
    services.session().borrow_mut().new_world(None);
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    let drain = || {
        let value = std::fs::read_to_string(&marker).unwrap_or_default();
        write(&marker, "");
        value
    };
    services.dock().borrow_mut().open_or_select_panel("hooks");
    services.sync_extension_windows();
    services.sync_extension_windows();
    assert_eq!(drain(), "visible\n");
    services
        .focus_extension_window(None, Some("hooks"))
        .unwrap();
    services
        .focus_extension_window(None, Some("hooks"))
        .unwrap();
    services
        .focus_extension_window(Some("other"), None)
        .unwrap();
    assert_eq!(drain(), "focus\n");
    services.session().borrow_mut().create_node();
    services.deliver_editor_events();
    assert_eq!(drain(), "hierarchy\nselection\n");
    let node = services.session().borrow().selected_node_ids()[0].clone();
    services.session().borrow_mut().set_node_transform(
        &node,
        [1.0, 2.0, 3.0],
        [0.0, 0.0, 0.0, 1.0],
        [1.0; 3],
    );
    services.deliver_editor_events();
    assert!(
        drain().is_empty(),
        "transform edits do not change the hierarchy"
    );
    services.postprocess_assets(crate::import_watcher::ImportedAssetChanges {
        events: vec![crate::import_watcher::AssetChangeEvent::imported(
            acacia_core::AssetId::new(),
            "assets/test.asset",
        )],
    });
    services.deliver_editor_events();
    assert_eq!(drain(), "project\n");
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("inspector");
    services.sync_extension_windows();
    assert_eq!(drain(), "lost\ninvisible\n");
    shutdown_startup_session().unwrap();
}

#[test]
fn a_window_registered_at_runtime_can_open_and_keep_its_menu_entry_after_closing() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        fixture.path(),
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public sealed class RuntimeWindow : EditorWindow { }
public static class RuntimeCommands
{
    [MenuItem("Tools/Open Runtime")]
    public static void Open()
    {
        EditorWindowRegistry.Register(new EditorWindowDescriptor("runtime", "Runtime", "Tools", DockArea.Right), () => new RuntimeWindow());
        EditorWindows.Open<RuntimeWindow>();
    }
    [MenuItem("Tools/Close Runtime")]
    public static void Close() => EditorWindows.Open<RuntimeWindow>().Close();
}
"#,
    );
    let services = window_services();
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(document.windows.is_empty());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services
        .execute_extension_command("menu:Tools/Open Runtime")
        .unwrap();
    assert!(
        services.dock().borrow().is_panel_mounted("runtime"),
        "runtime registration reaches the native dock"
    );
    assert!(services.extension_window_error("runtime").is_none());
    services
        .execute_extension_command("menu:Tools/Close Runtime")
        .unwrap();
    assert!(!services.dock().borrow().is_panel_mounted("runtime"));
    assert!(
        services
            .dock()
            .borrow()
            .window_menu_entries()
            .iter()
            .any(|entry| entry.id == "runtime"),
        "closing an instance keeps its runtime registration"
    );
    shutdown_startup_session().unwrap();
}

#[test]
fn multiple_window_instances_keep_their_panels_and_fields_across_reload() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("values.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

[EditorWindow("palette", Title = "Palette", Instances = EditorWindowInstances.Multiple)]
public sealed class Palette : EditorWindow
{
    public int Value;
    public override void OnEnable() => System.IO.File.AppendAllText(MARKER, Value + "\n");
}

public static class PaletteCommands
{
    private static int created;
    [MenuItem("Tools/New Palette")]
    public static void NewPalette() => EditorWindows.OpenNew<Palette>().Value = ++created;
}
"#
    .replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &source);
    let services = window_services();
    let install = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
        services.sync_extension_windows();
    };
    install();
    for _ in 0..2 {
        services
            .execute_extension_command("menu:Tools/New Palette")
            .unwrap();
    }
    let open = open_windows().unwrap();
    assert_eq!(open.len(), 2);
    assert!(
        open.values()
            .all(|content| content.declaration_id == "palette")
    );
    assert!(
        open.keys()
            .all(|id| services.dock().borrow().is_panel_mounted(id))
    );
    let second = open.keys().find(|id| id.as_str() != "palette").unwrap();
    assert!(services.dock().borrow_mut().float_panel(second));
    let views =
        crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    assert_eq!(views.windows.len(), 2);
    assert!(
        views
            .windows
            .iter()
            .all(|view| view.declaration_id == "palette" && view.error.is_none())
    );
    write(&marker, "");

    install();
    assert_eq!(
        open_windows().unwrap().keys().collect::<Vec<_>>(),
        open.keys().collect::<Vec<_>>()
    );
    assert!(
        services.dock().borrow().is_floating(second),
        "reload keeps each instance's dock placement"
    );
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "1\n2\n");
    shutdown_startup_session().unwrap();
}

fn source(marker: &Path, generation: &str) -> String {
    include_str!("window_fixture.cs")
        .replace(
            "MARKER",
            &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
        )
        .replace("GENERATION", generation)
}

#[test]
fn registered_windows_follow_mounts_commands_reload_failure_and_shutdown() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("windows.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source(&marker, "first"));
    let services = window_services();
    let install = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    let drain = || {
        let value = std::fs::read_to_string(&marker).unwrap_or_default();
        write(&marker, "");
        value
    };
    install();
    assert_eq!(drain(), "first:startup:enable\nfirst:startup:gui\n");
    assert!(services.sync_extension_windows());
    assert!(services.dock().borrow().is_panel_mounted("startup"));
    assert!(drain().is_empty());

    services.dock().borrow_mut().open_or_select_panel("main");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:enable\nfirst:main:gui\n");
    services.dock().borrow_mut().float_panel("main");
    services.sync_extension_windows();
    services.dock().borrow_mut().dock_floating_panel("main");
    services.sync_extension_windows();
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("inspector");
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "moving or hiding a tab must preserve its instance"
    );

    services.execute_extension_command("close").unwrap();
    assert!(!services.dock().borrow().is_panel_mounted("main"));
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:disable\n");
    services.execute_extension_command("open").unwrap();
    assert!(services.dock().borrow().is_panel_mounted("main"));
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:enable\nfirst:main:gui\n");
    services.dock().borrow_mut().toggle_panel("main");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:main:disable\n");

    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("self-close");
    services.sync_extension_windows();
    assert!(!services.dock().borrow().is_panel_mounted("self-close"));
    assert_eq!(
        drain(),
        "first:self-close:enable\nfirst:self-close:disable\n"
    );

    services.dock().borrow_mut().open_or_select_panel("failure");
    services.sync_extension_windows();
    assert!(
        services
            .extension_window_error("failure")
            .unwrap()
            .contains("fixture GUI failed")
    );
    assert!(!open_windows().unwrap().contains_key("failure"));
    assert_eq!(
        drain(),
        "first:failure:enable\nfirst:failure:gui\nfirst:failure:disable\n"
    );
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "a failed open must not retry every frame"
    );
    services.dock().borrow_mut().toggle_panel("failure");
    services.sync_extension_windows();
    services.dock().borrow_mut().open_or_select_panel("failure");
    services.sync_extension_windows();
    assert!(services.extension_window_error("failure").is_none());
    assert_eq!(drain(), "first:failure:enable\nfirst:failure:gui\n");
    services.dock().borrow_mut().toggle_panel("failure");
    services.sync_extension_windows();
    assert_eq!(drain(), "first:failure:disable\n");
    services.execute_extension_command("open").unwrap();
    drain();

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &source(&marker, "rejected"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    assert!(
        CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| {
                Err(ManagedEditorLoadError::Project("rejected".into()))
            })
            .is_err()
    );
    services.sync_extension_windows();
    assert!(
        drain().is_empty(),
        "a rejected candidate must run none of its code nor stop the running one"
    );
    assert!(open_windows().unwrap().contains_key("main"));

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &source(&marker, "next"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    install();
    // The old code stops before the new code starts, and the windows open
    // across the reload reopen in the new code without a round trip.
    assert_eq!(
        drain(),
        "first:deinitialize\nfirst:main:disable\nfirst:startup:disable\nnext:startup:enable\nnext:startup:gui\nnext:main:enable\nnext:main:gui\n"
    );
    services.sync_extension_windows();
    assert!(drain().is_empty());
    assert!(services.dock().borrow().is_panel_mounted("main"));
    assert_eq!(services.dock().borrow().title_for("main"), "next main");
    shutdown_startup_session().unwrap();
    shutdown_startup_session().unwrap();
    assert_eq!(
        drain(),
        "next:deinitialize\nnext:main:disable\nnext:startup:disable\n"
    );
}

#[test]
fn open_window_documents_and_repaints_reach_their_panel_views() {
    use crate::managed_editor::presentation::{EditorDeclarationSnapshot, RegisteredWindowView};
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("windows.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source(&marker, "first"));
    let services = window_services();
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.sync_extension_windows();
    let view = |id: &str| {
        EditorDeclarationSnapshot::from_services(&services)
            .windows
            .into_iter()
            .find(|window| window.id == id)
            .unwrap()
    };
    let closed = RegisteredWindowView {
        id: "main".into(),
        declaration_id: "main".into(),
        ..Default::default()
    };
    assert_eq!(view("main"), closed);

    services.dock().borrow_mut().open_or_select_panel("main");
    services.sync_extension_windows();
    let instance = view("main").instance;
    assert_ne!(instance, 0);
    assert_eq!(
        view("main"),
        RegisteredWindowView {
            instance,
            document: Some("Editor/first.html".into()),
            ..closed.clone()
        }
    );
    assert_eq!(
        view("startup").document,
        None,
        "a window that loads no document presents none"
    );
    services.execute_extension_command("repaint").unwrap();
    assert_eq!(view("main").repaints, 1);

    services.dock().borrow_mut().toggle_panel("main");
    services.sync_extension_windows();
    assert_eq!(view("main"), closed);
    shutdown_startup_session().unwrap();
}
