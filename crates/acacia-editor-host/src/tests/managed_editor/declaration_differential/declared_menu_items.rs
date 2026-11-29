use acacia_script_manifest::editor::{CommandDeclaration, MenuItemDeclaration};

use super::*;

/// A `[MenuItem]` on a private static method whose class constructor leaves a
/// mark, so the test sees exactly when the plugin's own code first runs.
const MENU_FIXTURE: &str = r#"
using Acacia.Editor;

namespace AcaciaEditorHostFixture;

public static class DeclaredMenu
{
    static DeclaredMenu() => System.IO.File.AppendAllText(MARKER, "static constructor\n");

    [MenuItem("Fixture/Bake Notes", Order = 15)]
    private static void Bake() => System.IO.File.AppendAllText(MARKER, "bake\n");
}
"#;

#[test]
fn declarations_load_without_running_plugin_code() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("menu.txt");
    let source = MENU_FIXTURE.replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);

    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(document.commands.contains(&CommandDeclaration {
        id: "menu:Fixture/Bake Notes".into(),
        display_name: "Bake Notes".into(),
        category: "Fixture".into(),
        description: String::new(),
    }));
    assert!(document.menu_items.contains(&MenuItemDeclaration {
        path: "Fixture/Bake Notes".into(),
        command_id: "menu:Fixture/Bake Notes".into(),
        order: 15,
    }));

    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::new(),
    );
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    assert!(
        !marker.exists(),
        "declaring the menu item must run none of the plugin's code"
    );

    services
        .execute_extension_command("menu:Fixture/Bake Notes")
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "static constructor\nbake\n"
    );
}
