use super::*;
use acacia_editor_protocol::EditorHostRequest;

const LEAVE_OPEN: &str = "fixture.undo.leave_open";
const ABANDON: &str = "fixture.undo.abandon";
const COMPLETE: &str = "fixture.undo.complete";

const PLUGIN_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Undo;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
public static class UndoScopeFixture {
    [OnCodeInitializing]
    public static void Initialize() {
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.undo.leave_open", "Leave Scope Open", "Fixture", ""),
            _ => { EditorUndo.BeginOperationScope("Left open"); });
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.undo.abandon", "Abandon Scope", "Fixture", ""),
            _ => AddLamp("Abandoned", complete: false));
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.undo.complete", "Complete Scope", "Fixture", ""),
            _ => AddLamp("Completed", complete: true));
    }

    private static void AddLamp(string label, bool complete) {
        using var scope = EditorUndo.BeginOperationScope(label);
        WorldNodes.CreateNode(new NodeCreateOptions("Lamp", NodeDimension.General));
        if (complete)
            scope.Complete();
    }
}
"#;

/// The services of a session with an empty world open, with the fixture's commands loaded from `directory`.
fn fixture_services(directory: &std::path::Path) -> std::rc::Rc<crate::editor_services::EditorServices> {
    let assembly = build_fixture_assembly(&managed_editor_dir(), directory, PLUGIN_SOURCE);
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let session = acacia_editor::session::EditorSession::from_state(state);
    let services = crate::editor_services::fixture::services_for_session(session);
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services
}

#[test]
fn a_scope_a_command_leaves_open_is_closed_and_reported_once() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let services = fixture_services(fixture.path());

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
        &EditorHostRequest::new(acacia_editor_protocol::routes::api::EDITOR_SESSION_UNDO_UNDO),
    );
    assert!(undo.is_success(), "undo after the command: {undo:?}");

    // Running it again opens and closes a new scope, reported on its own.
    services.execute_extension_command(LEAVE_OPEN).unwrap();
    assert_eq!(reports(), 2);
}

#[test]
fn a_scope_disposed_without_complete_takes_its_edits_back_with_a_warning() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let services = fixture_services(fixture.path());
    let state = || {
        let snapshot = services.session().borrow().snapshot();
        let warnings = snapshot
            .console_entries
            .iter()
            .filter(|entry| {
                entry.level == acacia_editor::state::ConsoleLevel::Warn && entry.message.contains("without Complete()")
            })
            .count();
        (snapshot.nodes.len(), snapshot.undo_label, warnings)
    };
    let (nodes, undo_label, _) = state();

    services.execute_extension_command(ABANDON).unwrap();
    assert_eq!(state(), (nodes, undo_label, 1));

    services.execute_extension_command(COMPLETE).unwrap();
    assert_eq!(state(), (nodes + 1, "Completed".to_owned(), 1));
}
