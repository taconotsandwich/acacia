use super::*;
use acacia_editor_protocol::EditorHostRequest;

const LEAVE_OPEN: &str = "fixture.undo.leave_open";

const PLUGIN_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
public sealed class UndoScopeFixture : EditorPlugin {
    public override void OnEnable(EditorPluginContext editor) {
        editor.Commands.Register(
            new CommandDescriptor("fixture.undo.leave_open", "Leave Scope Open", "Fixture", ""),
            _ => { EditorUndo.BeginOperationScope("Left open"); });
    }

    public override void OnDisable(EditorPluginContext editor) { }
}
"#;

#[test]
fn a_scope_a_command_leaves_open_is_closed_and_reported_once() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), PLUGIN_SOURCE);
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();

    services.execute_extension_command(LEAVE_OPEN).unwrap();

    let reports = || {
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("'Left open'"))
            .count()
    };
    assert_eq!(reports(), 1);
    // The session closed the scope: undo is no longer refused.
    let undo = services.dispatch(
        &acacia_editor::host::EditorHost::new(),
        crate::render_coordinator::tick::EditorSurfaceMetrics {
            world: None,
            asset_preview: None,
            game_view: None,
        },
        &EditorHostRequest::new(acacia_editor_protocol::routes::api::UNDO_EDITOR_UNDO_UNDO),
    );
    assert!(undo.is_success(), "undo after the command: {undo:?}");

    // Running it again opens and closes a new scope, reported on its own.
    services.execute_extension_command(LEAVE_OPEN).unwrap();
    assert_eq!(reports(), 2);
}
