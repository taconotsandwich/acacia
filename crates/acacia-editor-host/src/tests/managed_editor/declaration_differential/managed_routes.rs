use super::editor_events::{install, literal, playable_services};
use super::*;
use crate::session_thread::SessionThread;
use acacia_editor::host::package_routes::LiveRouteServices;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, routes::api};

const READ_SELECTION: &str = "fixture.routes.read_selection";

const SELECTION_PLUGIN: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
public static class ManagedRouteSelectionFixture {
    [OnCodeInitializing]
    public static void Initialize() {
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.routes.read_selection", "Read Selection", "Fixture", ""),
            _ => {
                var selected = Selection.Nodes;
                if (selected.Count != 1)
                    throw new System.InvalidOperationException($"expected 1 selected node, got {selected.Count}");
                WorldNodes.Rename(selected[0], "Observed_" + selected[0].Value);
            }
        );
    }
}
"#;

#[test]
fn managed_route_handler_reads_selection_through_public_csharp_api() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), SELECTION_PLUGIN);

    let alpha_id = uuid::Uuid::new_v4().to_string();
    let beta_id = uuid::Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.new_world_with_root("assets/routes.node", NodeDimension::D3);
    state.set_nodes(vec![
        Node::new_with_dimension(&alpha_id, "Alpha", NodeDimension::D3),
        Node::new_with_dimension(&beta_id, "Beta", NodeDimension::D3),
    ]);
    let session = acacia_editor::session::EditorSession::from_state(state);
    let thread = SessionThread::spawn_services(move || {
        std::rc::Rc::try_unwrap(crate::editor_services::fixture::services_for_session(session))
            .map_err(|_| "unexpected fixture service owner".into())
    })
    .unwrap();

    let selected_id = alpha_id.clone();
    thread
        .handle()
        .with_services(move |services| {
            let declarations = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
                .unwrap();
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    declarations,
                    ExtensionProvider::CoreClr,
                ))
                .unwrap();
            assert!(services.session().borrow_mut().select_node(&selected_id).is_success());
        })
        .unwrap();

    let response = thread.handle().dispatch(
        EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument("commandId", READ_SELECTION.into()),
    );
    assert!(response.is_success(), "{response:?}");

    let frame = thread.handle().read();
    let alpha = frame.snapshot.nodes.iter().find(|node| node.id == alpha_id).unwrap();
    assert_eq!(alpha.name, format!("Observed_{alpha_id}"));
    thread.stop().unwrap();
}

#[test]
fn bespoke_package_tool_exports_are_not_bound_in_managed_bootstrap() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _dotnet = managed_editor_dir();
    let _declarations = load_startup_declarations(None).unwrap();
    let editor = EditorBinding::bind().unwrap();
    for export in ["InvokeTerrain2DShapeTool", "InvokeTilemapBrush"] {
        // SAFETY: probe-only lookup verifying the legacy entry point no longer exists; never invoked.
        let resolved: Result<unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32, _> =
            unsafe { editor.fn_ptr(export) };
        assert!(resolved.is_err(), "legacy export '{export}' must be removed");
    }
}

#[test]
fn managed_route_dispatch_without_loaded_extensions_returns_state_error() {
    crate::initialize_editor_registry();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    let response = services.dispatch_managed_route(&EditorHostRequest::new(
        api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS,
    ));
    let error = response.error.expect("unloaded managed code must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(!error.message.to_ascii_lowercase().contains("unknown route"));
}

#[test]
fn package_managed_route_read_does_not_refresh_windows_while_write_does() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let validators_log = fixture.path().join("validators.txt");
    let source = format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

[EditorWindow("route-monitor")]
public sealed class RouteMonitorWindow : EditorWindow {{
    internal static RouteMonitorWindow? Current;
    protected override void OnEnable() => Current = this;
    internal void MarkUpdated(string title) {{
        Title = title;
        Repaint();
    }}
}}

public static class PackageRouteRefreshFixture {{
    [OnCodeInitializing]
    public static void Initialize() {{
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.routes.mutate_window", "Mutate Window", "Fixture", ""),
            _ => RouteMonitorWindow.Current?.MarkUpdated("Updated By Route")
        );
    }}

    [MenuItem("Fixture/RouteValidate", Validate = true)]
    private static bool ValidateRoute() {{
        System.IO.File.AppendAllText({validators}, "v\n");
        return true;
    }}

    [MenuItem("Fixture/RouteValidate")]
    private static void RunRoute() {{}}
}}
"#,
        validators = literal(&validators_log),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let services = std::rc::Rc::new(playable_services().unwrap());
    let validator_reads = || {
        std::fs::read_to_string(&validators_log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        services.dock().borrow_mut().open_or_select_panel("route-monitor");
        services.sync_extension_windows();
        services.deliver_editor_events();

        let refreshes_before = services.managed_window_refreshes();
        let reads_before = validator_reads();
        let repaints_before = services.extension_window_content("route-monitor").unwrap().repaints;

        let read_request = EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS);
        let read = LiveRouteServices::dispatch_managed_route(services.as_ref(), &read_request);
        assert!(read.is_success(), "{read:?}");
        services.deliver_editor_events();
        assert_eq!(
            services.managed_window_refreshes(),
            refreshes_before,
            "package managed route read must not refresh managed windows"
        );
        assert_eq!(
            validator_reads(),
            reads_before,
            "package managed route read must not invalidate menu validators"
        );

        let write_request = EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
            .with_argument("commandId", "fixture.routes.mutate_window".into());
        let written = LiveRouteServices::dispatch_managed_route(services.as_ref(), &write_request);
        assert!(written.is_success(), "{written:?}");
        services.deliver_editor_events();
        assert_eq!(services.managed_window_refreshes(), refreshes_before + 1);
        let window = services.extension_window_content("route-monitor").unwrap();
        assert_eq!(window.title, "Updated By Route");
        assert_eq!(window.repaints, repaints_before + 1);

        let refreshes_after_write = services.managed_window_refreshes();
        let generic = services.dispatch_managed_route(&read_request);
        assert!(generic.is_success(), "{generic:?}");
        services.deliver_editor_events();
        assert_eq!(
            services.managed_window_refreshes(),
            refreshes_after_write + 1,
            "generic managed routes keep refreshing managed windows"
        );
    }
    services.shutdown_with_host();
}
