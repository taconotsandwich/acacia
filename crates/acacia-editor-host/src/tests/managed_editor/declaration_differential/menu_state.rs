use super::editor_events::{install, literal, playable_services};
use super::*;
use crate::managed_editor::presentation::EditorDeclarationSnapshot;
use crate::session_thread::SessionThread;

/// A menu item with a shortcut, enabled only while something is selected,
/// which its validator asks the editor for.
fn bake_source(marker: &Path) -> String {
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.World;
using Acacia.Editor.Windows;
public static class BakeMenu {{
    [MenuItem("Fixture/Bake", Shortcut = "Ctrl+Shift+B")]
    private static void Bake() => System.IO.File.WriteAllText({}, "baked");
    [MenuItem("Fixture/Bake", Validate = true)]
    private static bool CanBake() => Selection.Nodes.Count > 0;
}}
"#,
        literal(marker)
    )
}

#[test]
fn menu_item_disabled_by_validator_and_refreshed_on_selection_change() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("bake.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &bake_source(&marker));
    let thread = SessionThread::spawn_services(playable_services).unwrap();
    let handle = thread.handle();
    handle
        .with_services(move |services| install(services, &assembly))
        .unwrap()
        .unwrap();
    let bake = || {
        handle
            .with_services(|services| {
                let entry = EditorDeclarationSnapshot::from_services(services)
                    .menus
                    .into_iter()
                    .find(|entry| entry.command_id == "menu:Fixture/Bake")
                    .expect("the declared item is in the menus");
                (entry.enabled, entry.shortcut.map(|chord| chord.to_string()))
            })
            .unwrap()
    };
    let shortcut = Some("Ctrl+Shift+B".to_owned());
    assert_eq!(bake(), (false, shortcut.clone()), "nothing is selected");

    assert!(
        handle
            .with_services(|services| services.session().borrow_mut().create_node().is_success())
            .unwrap()
    );
    assert_eq!(bake(), (true, shortcut.clone()), "the new node is selected");

    assert!(
        handle
            .with_services(|services| services.session().borrow_mut().clear_selection().is_success())
            .unwrap()
    );
    assert_eq!(bake(), (false, shortcut), "the selection was cleared");

    let error = handle
        .with_services(|services| services.execute_extension_command("menu:Fixture/Bake"))
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(
            error,
            crate::editor_services::ExtensionServiceError::CommandDisabled { .. }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("is disabled"), "{error}");
    assert!(!marker.exists(), "a disabled command does not run");

    thread.stop().unwrap();
}
