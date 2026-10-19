//! The editor declaration attributes: each hook, `#[menu_item]`, `#[overlay]`
//! and `#[settings_page]` lands in the editor declaration slice as the data a
//! hand-written declaration would be.

use acacia_script_rs::editor::{
    menu_item, on_code_deinitializing, on_code_initializing, on_code_loaded, on_code_unloading,
    on_entering_edit_mode, on_exiting_edit_mode, on_exiting_play_mode, overlay, settings_page,
    EditorCommand, EditorDeclaration, EditorDeclarationKind, EditorHook, EditorMenuItem,
    EditorOverlay, EditorSettingsPage, EDITOR_DECLARATIONS,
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

#[menu_item("Tools/Bake Lights", order = 20)]
fn bake_lights() {}

#[overlay(id = "tests.overlay.stats", title = "Stats", default_display = true)]
#[allow(dead_code)]
struct StatsOverlay;

#[overlay(id = "tests.overlay.grid")]
#[allow(dead_code)]
struct GridOverlay {
    cells: u32,
}

#[settings_page("Project/Acme", keywords = ["acme", "physics"])]
#[allow(dead_code)]
struct AcmeSettings;

#[settings_page("Preferences/Grid", scope = "user")]
#[allow(dead_code)]
struct GridPreferences;

fn declared(kind: EditorDeclarationKind) -> EditorDeclaration {
    EditorDeclaration {
        plugin: crate_name(),
        kind,
    }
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
    assert!(
        EDITOR_DECLARATIONS.contains(&declared(EditorDeclarationKind::Command(EditorCommand {
            id: "menu:Tools/Bake Lights",
            display_name: "Bake Lights",
            category: "Tools",
            description: "",
        })))
    );
    assert!(
        EDITOR_DECLARATIONS.contains(&declared(EditorDeclarationKind::MenuItem(EditorMenuItem {
            path: "Tools/Bake Lights",
            command_id: "menu:Tools/Bake Lights",
            order: 20,
        })))
    );
}

#[test]
fn overlay_declares_the_type_as_a_viewport_overlay() {
    for expected in [
        EditorOverlay {
            id: "tests.overlay.stats",
            title: "Stats",
            default_display: true,
        },
        EditorOverlay {
            id: "tests.overlay.grid",
            title: "GridOverlay",
            default_display: false,
        },
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&declared(EditorDeclarationKind::Overlay(expected))),
            "missing {expected:?}"
        );
    }
}

#[test]
fn settings_page_declares_the_type_under_its_path_with_scope_and_keywords() {
    for expected in [
        EditorSettingsPage {
            path: "Project/Acme",
            scope: "project",
            keywords: &["acme", "physics"],
        },
        EditorSettingsPage {
            path: "Preferences/Grid",
            scope: "user",
            keywords: &[],
        },
    ] {
        assert!(
            EDITOR_DECLARATIONS.contains(&declared(EditorDeclarationKind::SettingsPage(expected))),
            "missing {expected:?}"
        );
    }
}

#[test]
fn the_attributes_declare_nothing_else() {
    assert_eq!(EDITOR_DECLARATIONS.len(), 13);
}
