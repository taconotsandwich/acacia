use acacia_script_rs::editor::*;

macro_rules! declaration {
    ($name:ident, $kind:expr) => {
        #[acacia_script_rs::editor::linkme::distributed_slice(EDITOR_DECLARATIONS)]
        #[linkme(crate = acacia_script_rs::editor::linkme)]
        static $name: EditorDeclaration = EditorDeclaration {
            plugin: "shell.reload",
            kind: $kind,
        };
    };
}

declaration!(
    COMMAND,
    EditorDeclarationKind::Command(EditorCommand {
        id: "shell.reload.first",
        display_name: "First command",
        category: "Reload",
        description: "Rebuild completion fixture",
    })
);

declaration!(
    MENU,
    EditorDeclarationKind::MenuItem(EditorMenuItem {
        path: "Reload/First command",
        command_id: "shell.reload.first",
        order: 0,
    })
);

declaration!(
    NODE,
    EditorDeclarationKind::NodeCreation(EditorNodeCreation {
        id: "shell.reload.first.node",
        menu_path: "Create/First node",
        display_name: "First node",
        dimension: "general",
        components: &[],
        icon_id: "plus",
        order: 0,
        placement: "none",
        command_id: None,
    })
);

declaration!(
    INSPECTOR,
    EditorDeclarationKind::InspectorEditor(EditorInspectorEditor {
        id: "shell.reload.first.inspector",
        component_type: EditorComponentType {
            stable_id: "ReloadComponent",
            display_name: "Reload Component",
        },
        display_name: "First inspector",
        priority: 10,
    })
);
