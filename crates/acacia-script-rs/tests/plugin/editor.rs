//! The editor declaration attributes: each hook, `#[menu_item]`,
//! `#[shortcut]`, `#[draw_gizmo]`, `#[overlay]` and `#[settings_page]` lands
//! in the editor declaration slice as the data a hand-written declaration
//! would be. The attributes are not part of the script API, which games
//! name, so the test names the derive crate that defines them.

use acacia_script_host::{
    editor::EDITOR_DECLARATIONS, editor::EditorAssetAction, editor::EditorCommand, editor::EditorDeclaration,
    editor::EditorDeclarationKind, editor::EditorGizmoDrawer, editor::EditorHook, editor::EditorMenuItem,
    editor::EditorNodeCreation, editor::EditorOverlayDescriptor, editor::EditorSettingsPage, editor::EditorShortcut,
    editor::GizmoTarget, editor::GizmoType,
};
use acacia_script_rs_derive::{
    draw_gizmo, editor_window, menu_item, on_code_deinitializing, on_code_initializing, on_code_loaded,
    on_code_unloading, on_entering_edit_mode, on_exiting_edit_mode, on_exiting_play_mode, overlay, settings_page,
    shortcut,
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

#[draw_gizmo(super::Full, selected, not_selected)]
fn draw_reach(target: GizmoTarget<super::Full>, state: GizmoType) {
    let _ = (target.position(), state.contains(GizmoType::SELECTED));
}

#[draw_gizmo(super::Full, selected)]
fn draw_aim(_target: GizmoTarget<super::Full>, _state: GizmoType) {}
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

#[menu_item("Assets/Reimport Textures")]
fn reimport_textures() {}

#[menu_item("Create/Acme/Spawner", order = 3)]
fn create_spawner() {}

#[menu_item(
    "Create/Acme/Camera",
    order = 4,
    dimension = "3d",
    components = ["acacia.render3d.Camera3D"]
)]
fn create_camera() {}

#[shortcut("acme.palette.next", "Tab", context = "acme.palette")]
fn next() {}

fn declared(kind: EditorDeclarationKind) -> EditorDeclaration {
    EditorDeclaration {
        plugin: crate_name(),
        kind,
    }
}

#[editor_window(
    id = "tests.window.palette",
    title = "Palette",
    category = "Tools",
    dock = "Left",
    instances = "Multiple",
    opens = [("PaletteData", "acaciadata", 2), ("SwatchData", "swatch", -1)]
)]
#[allow(dead_code)]
struct PaletteWindow;

#[editor_window(id = "tests.window.notes")]
#[allow(dead_code)]
struct NotesWindow;

#[test]
fn editor_window_attributes_declare_options_and_defaults() {
    use acacia_script_host::editor::EditorWindowOpens;
    use acacia_script_manifest::editor::EditorWindowInstances::{Multiple, Single};
    const PALETTE_OPENS: &[EditorWindowOpens] = &[
        EditorWindowOpens {
            data_type: "PaletteData",
            extension: "acaciadata",
            order: 2,
        },
        EditorWindowOpens {
            data_type: "SwatchData",
            extension: "swatch",
            order: -1,
        },
    ];
    for (id, title, category, dock, instances, opens) in [
        (
            "tests.window.palette",
            "Palette",
            "Tools",
            "Left",
            Multiple,
            PALETTE_OPENS,
        ),
        ("tests.window.notes", "NotesWindow", "General", "Right", Single, &[]),
    ] {
        assert!(EDITOR_DECLARATIONS.contains(&declared(EditorDeclarationKind::Window(
            acacia_script_host::editor::EditorWindowDescriptor {
                id,
                title,
                category,
                default_dock_area: dock,
                instances,
                opens,
            }
        ))));
    }
}

fn command(id: &'static str, display_name: &'static str, category: &'static str) -> EditorDeclaration {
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
        assert!(EDITOR_DECLARATIONS.contains(&expected), "missing {expected:?}");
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
        assert!(EDITOR_DECLARATIONS.contains(&expected), "missing {expected:?}");
    }
}

#[test]
fn assets_and_create_menu_items_lower_to_an_asset_action_and_a_create_entry() {
    for expected in [
        command("menu:Assets/Reimport Textures", "Reimport Textures", "Assets"),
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
        command("menu:Create/Acme/Camera", "Camera", "Create"),
        declared(EditorDeclarationKind::NodeCreation(EditorNodeCreation {
            id: "menu:Create/Acme/Camera",
            menu_path: "Create/Acme/Camera",
            display_name: "Camera",
            dimension: "3d",
            components: &[acacia_script_host::editor::EditorComponentType {
                stable_id: "acacia.render3d.Camera3D",
                display_name: "acacia.render3d.Camera3D",
            }],
            icon_id: "document",
            order: 4,
            placement: "none",
            command_id: Some("menu:Create/Acme/Camera"),
        })),
    ] {
        assert!(EDITOR_DECLARATIONS.contains(&expected), "missing {expected:?}");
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
        assert!(EDITOR_DECLARATIONS.contains(&expected), "missing {expected:?}");
    }
}

#[test]
fn draw_gizmo_declares_a_drawer_for_the_script_in_the_states_it_names() {
    let component = concat!(env!("CARGO_CRATE_NAME"), "::Full");
    for (method, not_selected) in [("draw_reach", true), ("draw_aim", false)] {
        let expected = declared(EditorDeclarationKind::GizmoDrawer(EditorGizmoDrawer {
            component,
            type_name: module_path!(),
            method,
            selected: true,
            not_selected,
        }));
        assert!(EDITOR_DECLARATIONS.contains(&expected), "missing {expected:?}");
    }
    assert!((GizmoType::SELECTED | GizmoType::NOT_SELECTED).contains(GizmoType::NOT_SELECTED));
    assert!(!GizmoType::SELECTED.contains(GizmoType::NOT_SELECTED));
}

#[test]
fn overlay_declares_the_type_as_a_viewport_overlay() {
    for expected in [
        EditorOverlayDescriptor {
            id: "tests.overlay.stats",
            title: "Stats",
            default_display: true,
        },
        EditorOverlayDescriptor {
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
fn field_drawer_identity_matches_the_stable_hash_of_the_canonical_key() {
    use acacia_script_host::export::field_drawer_identity;

    for name in ["game::Range", "script://Rust/game::Range"] {
        assert_eq!(field_drawer_identity(name), 0x55d01129801aa3101386f3e001e6ad50);
    }
    assert_eq!(field_drawer_identity("A"), 0xd228cb694f1a8caf78912b704e4a6204);
    assert_eq!(field_drawer_identity("I"), 0xd228cb69471a8caf78912b704e4a582c);
}

#[test]
fn gizmo_target_preserves_nonuniform_and_mirrored_scale() {
    use acacia_script_host::editor::GizmoInput;

    let fields = acacia_script_host::export::AuthoredScriptFields::default();
    let target = GizmoTarget::<super::Full>::from_input(GizmoInput {
        node: "scaled-node",
        position: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [2.0, -3.0, 0.5],
        fields: &fields,
    });
    assert_eq!(target.scale(), [2.0, -3.0, 0.5]);
}

#[test]
fn declaration_documents_sort_command_identities_independently_of_link_order() {
    use acacia_script_host::editor::document::declarations_from;
    use acacia_script_manifest::editor::DeclarationLevel;

    let entries = [command("z.last", "Last", "Tools"), command("a.first", "First", "Tools")];
    let document = declarations_from(&entries, DeclarationLevel::Project);
    assert_eq!(
        document
            .commands
            .iter()
            .map(|command| command.id.as_str())
            .collect::<Vec<_>>(),
        ["a.first", "z.last"]
    );
}
