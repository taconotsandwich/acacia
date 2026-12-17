use acacia_script_rs::__private::*;

macro_rules! declaration {
    ($name:ident, $kind:expr) => {
        #[acacia_script_rs::__private::linkme::distributed_slice(EDITOR_DECLARATIONS)]
        #[linkme(crate = acacia_script_rs::__private::linkme)]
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
    COMPONENT_EDITOR,
    EditorDeclarationKind::ComponentEditor(EditorComponentEditor {
        component_type: "script://GameAssembly/Reload.ReloadComponent",
        editor_type: "Reload.FirstEditor",
    })
);
