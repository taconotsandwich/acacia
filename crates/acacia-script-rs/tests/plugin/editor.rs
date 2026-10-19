//! The editor declaration attributes: each hook, `#[menu_item]` and
//! `#[shortcut]` lands in the editor declaration slice as the data a
//! hand-written declaration would be.

use acacia_script_rs::editor::{
    menu_item, on_code_deinitializing, on_code_initializing, on_code_loaded, on_code_unloading,
    on_entering_edit_mode, on_exiting_edit_mode, on_exiting_play_mode, shortcut, EditorAssetAction,
    EditorCommand, EditorDeclaration, EditorDeclarationKind, EditorHook, EditorMenuItem,
    EditorNodeCreation, EditorShortcut, EDITOR_DECLARATIONS,
};

use super::crate_name;

#[on_code_deinitializing]
fn deinitializing() {}

#[on_code_unloading(order = -2)]
fn unloading() {}

#[on_code_loaded]
fn loaded() {}

#[on_code_initializing(order = 7)]
fn initializing() {}

#[on_exiting_edit_mode]
fn exiting_edit_mode() {}

#[on_exiting_play_mode]
fn exiting_play_mode() {}

#[on_entering_edit_mode]
fn entering_edit_mode() {}

#[menu_item("Tools/Bake Lights", order = 20, shortcut = "Ctrl+Shift+B")]
fn bake_lights() {}

#[menu_item("Assets/Reimport Textures")]
fn reimport_textures() {}

#[menu_item("Create/Acme/Spawner", order = 3)]
fn create_spawner() {}

#[shortcut("acme.palette.next", "Tab", context = "acme.palette")]
fn next() {}

fn declared(kind: EditorDeclarationKind) -> EditorDeclaration {
    EditorDeclaration {
        plugin: crate_name(),
        kind,
    }
}

fn command(
    id: &'static str,
    display_name: &'static str,
    category: &'static str,
) -> EditorDeclaration {
    declared(EditorDeclarationKind::Command(EditorCommand {
        id,
        display_name,
        category,
        description: "",
    }))
}

fn hook(kind: &'static str, method: &'static str, order: i32) -> EditorDeclaration {
    declared(EditorDeclarationKind::Hook(EditorHook {
        kind,
        type_name: module_path!(),
        method,
        order,
    }))
}

#[test]
fn hook_attributes_declare_each_hook_kind() {
    for expected in [
        hook("codeDeinitializing", "deinitializing", 0),
        hook("codeUnloading", "unloading", -2),
        hook("codeLoaded", "loaded", 0),
        hook("codeInitializing", "initializing", 7),
        hook("exitingEditMode", "exiting_edit_mode", 0),
        hook("exitingPlayMode", "exiting_play_mode", 0),
        hook("enteringEditMode", "entering_edit_mode", 0),
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&expected),
            "missing {expected:?}"
        );
    }
}

#[test]
fn menu_item_declares_a_command_and_the_entry_that_invokes_it() {
    for expected in [
        command("menu:Tools/Bake Lights", "Bake Lights", "Tools"),
        declared(EditorDeclarationKind::MenuItem(EditorMenuItem {
            path: "Tools/Bake Lights",
            command_id: "menu:Tools/Bake Lights",
            order: 20,
        })),
        declared(EditorDeclarationKind::Shortcut(EditorShortcut {
            command_id: "menu:Tools/Bake Lights",
            shortcut: "Ctrl+Shift+B",
            context: None,
        })),
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&expected),
            "missing {expected:?}"
        );
    }
    assert_eq!(EDITOR_DECLARATIONS.len(), 16);
}

#[test]
fn assets_and_create_menu_items_lower_to_an_asset_action_and_a_create_entry() {
    for expected in [
        command(
            "menu:Assets/Reimport Textures",
            "Reimport Textures",
            "Assets",
        ),
        declared(EditorDeclarationKind::AssetAction(EditorAssetAction {
            id: "menu:Assets/Reimport Textures",
            menu_path: "Assets/Reimport Textures",
            display_name: "Reimport Textures",
            extensions: &[],
            icon_id: "document",
            order: 0,
            command_id: Some("menu:Assets/Reimport Textures"),
        })),
        command("menu:Create/Acme/Spawner", "Spawner", "Create"),
        declared(EditorDeclarationKind::NodeCreation(EditorNodeCreation {
            id: "menu:Create/Acme/Spawner",
            menu_path: "Create/Acme/Spawner",
            display_name: "Spawner",
            dimension: "general",
            components: &[],
            icon_id: "document",
            order: 3,
            placement: "none",
            command_id: Some("menu:Create/Acme/Spawner"),
        })),
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&expected),
            "missing {expected:?}"
        );
    }
    assert!(!EDITOR_DECLARATIONS.iter().any(|declaration| matches!(
        declaration.kind,
        EditorDeclarationKind::MenuItem(EditorMenuItem { path, .. })
            if path.starts_with("Assets/") || path.starts_with("Create/")
    )));
}

#[test]
fn shortcut_declares_a_command_and_its_chord_in_one_window() {
    for expected in [
        command("acme.palette.next", "next", "Shortcuts"),
        declared(EditorDeclarationKind::Shortcut(EditorShortcut {
            command_id: "acme.palette.next",
            shortcut: "Tab",
            context: Some("acme.palette"),
        })),
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&expected),
            "missing {expected:?}"
        );
    }
}
