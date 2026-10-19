use super::*;
use serde_json::json;

fn editor(component: &str, editor_type: &str) -> ComponentEditorDeclaration {
    ComponentEditorDeclaration {
        component_type: component.to_string(),
        editor_type: editor_type.to_string(),
    }
}

fn editor_document(component: &str, editor_type: &str) -> ManagedEditorDeclarations {
    ManagedEditorDeclarations {
        component_editors: vec![editor(component, editor_type)],
        ..ManagedEditorDeclarations::default()
    }
}

#[test]
fn composed_component_editor_conflict_names_both_producers_and_keeps_original() {
    let mut managed = editor_document("game.Turret", "Managed.TurretEditor");
    managed.loaded_plugin_assemblies = vec!["managed.dll".to_string()];
    let before = managed.clone();
    let rust = editor_document("game.Turret", "Rust.TurretEditor");

    let error = managed
        .append(rust, "managed plugin", "Rust plugin")
        .unwrap_err();

    let message = error.to_string();
    for expected in [
        "component editor",
        "game.Turret",
        "managed plugin",
        "Rust plugin",
    ] {
        assert!(message.contains(expected), "missing {expected}: {message}");
    }
    assert_eq!(managed, before);
}

#[test]
fn append_rejects_duplicates_inside_either_producer_before_mutating() {
    for duplicate_on_left in [false, true] {
        let mut left = editor_document("left.Component", "LeftEditor");
        let mut right = editor_document("right.Component", "RightEditor");
        let (duplicate, owner) = if duplicate_on_left {
            (&mut left, "managed plugin")
        } else {
            (&mut right, "Rust plugin")
        };
        duplicate
            .component_editors
            .push(duplicate.component_editors[0].clone());
        let before = left.clone();

        let error = left
            .append(right, "managed plugin", "Rust plugin")
            .unwrap_err();

        assert!(error.to_string().contains(owner), "{error}");
        assert_eq!(left, before);
    }
}

#[test]
fn shared_validator_rejects_each_kind_of_duplicate_identity() {
    let cases = [
        (
            "windows",
            "window",
            json!({"id":"same","title":"Window","category":"Game","defaultDockArea":"Left"}),
        ),
        (
            "commands",
            "command",
            json!({"id":"same","displayName":"Command","category":"Game","description":""}),
        ),
        (
            "menuItems",
            "menu item",
            json!({"path":"same","commandId":"command","order":0}),
        ),
        (
            "shortcuts",
            "shortcut command",
            json!({"commandId":"same","shortcut":"Ctrl+T"}),
        ),
        (
            "nodeCreations",
            "node creation",
            json!({"id":"same","menuPath":"Create/Game","displayName":"Game","dimension":"general","iconId":"","order":0,"placement":"child"}),
        ),
        (
            "tools",
            "tool",
            json!({"id":"same","displayName":"Tool","tool":"Move","iconId":"","order":0}),
        ),
        (
            "assetActions",
            "asset action",
            json!({"id":"same","menuPath":"Assets/Game","displayName":"Action","iconId":"","order":0}),
        ),
        (
            "assetPreviewProviders",
            "asset preview provider",
            json!({"id":"same","displayName":"Preview","order":0}),
        ),
        (
            "overlays",
            "overlay",
            json!({"id":"same","title":"Overlay","mode":"Scene","order":0}),
        ),
        (
            "componentEditors",
            "component editor",
            serde_json::to_value(editor("same", "Editor")).unwrap(),
        ),
        (
            "buildProcessors",
            "build processor",
            json!({"typeName":"same"}),
        ),
    ];
    for (field, kind, declaration) in cases {
        let document = json!({field: [declaration.clone(), declaration]}).to_string();

        let error = parse_declarations(&document).unwrap_err();

        let message = error.to_string();
        assert!(message.contains(kind), "{field}: {message}");
        assert!(message.contains("same"), "{field}: {message}");
    }
}

#[test]
fn different_commands_cannot_claim_the_same_shortcut_chord() {
    let mut left = ManagedEditorDeclarations {
        shortcuts: vec![ShortcutDeclaration {
            command_id: "left.command".to_string(),
            shortcut: "Ctrl+T".to_string(),
        }],
        ..ManagedEditorDeclarations::default()
    };
    let right = ManagedEditorDeclarations {
        shortcuts: vec![ShortcutDeclaration {
            command_id: "right.command".to_string(),
            shortcut: "Ctrl+T".to_string(),
        }],
        ..ManagedEditorDeclarations::default()
    };

    let error = left
        .append(right, "managed plugin", "Rust plugin")
        .unwrap_err();

    let message = error.to_string();
    assert!(message.contains("shortcut chord"), "{message}");
    assert!(message.contains("Ctrl+T"), "{message}");
}

#[test]
fn command_references_and_ids_from_different_kinds_do_not_conflict() {
    let mut left = editor_document("game.command", "Editor");
    left.commands.push(CommandDeclaration {
        id: "game.command".to_string(),
        display_name: "Game".to_string(),
        category: "Game".to_string(),
        description: String::new(),
    });
    left.menu_items.push(MenuItemDeclaration {
        path: "Game/Command".to_string(),
        command_id: "game.command".to_string(),
        order: 0,
    });
    let right = ManagedEditorDeclarations {
        windows: vec![EditorWindowDeclaration {
            id: "game.command".to_string(),
            title: "Game".to_string(),
            category: "Game".to_string(),
            default_dock_area: "Left".to_string(),
        }],
        menu_items: vec![MenuItemDeclaration {
            path: "Tools/Command".to_string(),
            command_id: "game.command".to_string(),
            order: 0,
        }],
        shortcuts: vec![ShortcutDeclaration {
            command_id: "game.command".to_string(),
            shortcut: "Ctrl+G".to_string(),
        }],
        ..ManagedEditorDeclarations::default()
    };

    left.append(right, "managed plugin", "Rust plugin").unwrap();

    assert_eq!(left.menu_items.len(), 2);
    assert_eq!(left.component_editors.len(), 1);
    assert_eq!(left.windows.len(), 1);
    validate_declarations(&left).unwrap();
}

#[test]
fn successful_composition_deduplicates_loaded_assemblies() {
    let mut left = editor_document("left.Component", "Editor");
    left.loaded_plugin_assemblies = vec!["shared.dll".to_string(), "managed.dll".to_string()];
    let mut right = editor_document("right.Component", "Editor");
    right.loaded_plugin_assemblies = vec!["rust.dll".to_string(), "shared.dll".to_string()];

    left.append(right, "managed plugin", "Rust plugin").unwrap();

    assert_eq!(left.component_editors.len(), 2);
    assert_eq!(
        left.loaded_plugin_assemblies,
        ["managed.dll", "rust.dll", "shared.dll"]
    );
}

#[test]
fn invalid_incoming_declaration_leaves_original_unchanged() {
    let mut left = editor_document("left.Component", "Editor");
    let before = left.clone();
    let right = ManagedEditorDeclarations {
        windows: vec![EditorWindowDeclaration {
            id: "window".to_string(),
            title: "Game".to_string(),
            category: "Game".to_string(),
            default_dock_area: "Unknown".to_string(),
        }],
        ..ManagedEditorDeclarations::default()
    };

    assert!(left.append(right, "managed plugin", "Rust plugin").is_err());
    assert_eq!(left, before);
}
